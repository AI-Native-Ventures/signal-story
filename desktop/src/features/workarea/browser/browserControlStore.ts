import {
  browserBroker,
  type BrowserActionEntry,
  type BrowserBrokerEvent,
  type BrowserConfirmation,
  type BrowserGrant,
} from "../../../shared/api/browserBroker.ts";
import { browserSendRules } from "../../../shared/api/browserSendRules.ts";
import {
  redactText,
  sanitizeUntrusted,
} from "../../../../electron/browser-broker/redaction.mjs";
import { browserApprovalOrigin } from "./browserTaskScope.ts";

export type BrowserControlState = {
  enabled: boolean;
  /**
   * Default access: AI employees of this business share its tabs with no
   * approval. False on the packaged gate, where grants are made by the person.
   */
  defaultAccess: boolean;
  loading: boolean;
  recoveryRequired: boolean;
  busy: string | null;
  error: string | null;
  grant: BrowserGrant | null;
  pending: readonly BrowserConfirmation[];
  requestedSites: readonly string[];
  sendOrigins: readonly string[];
  log: readonly BrowserActionEntry[];
};

/** One tab's person controls. No community state or permission is persisted here. */
export function createBrowserControlStore({
  businessId,
  tabId,
  taskId,
  communityOrigin,
  api = browserBroker,
  sendRules = browserSendRules,
}: {
  businessId: string;
  tabId: string;
  taskId: string | null;
  communityOrigin: string | null;
  api?: typeof browserBroker;
  sendRules?: typeof browserSendRules;
}) {
  let state: BrowserControlState = {
    enabled: false,
    defaultAccess: false,
    loading: true,
    recoveryRequired: false,
    busy: null,
    error: null,
    grant: null,
    pending: [],
    requestedSites: [],
    sendOrigins: [],
    log: [],
  };
  const listeners = new Set<() => void>();
  let alive = true;
  let lifetime = 0;
  let started = false;
  let revision = 0;
  let operationId = 0;
  let unsubscribe = () => {};
  let unsubscribeSendRules = () => {};
  let refreshPromise: Promise<void> | null = null;
  let refreshAgain = false;
  const siteRequests = new Map<string, readonly string[]>();
  /**
   * The sites still waiting for the person. A site the grant already holds has
   * nothing left to ask: under default access the broker approves the
   * addresses an agent opens itself, after the page asked once.
   */
  const awaitingApproval = (grant: BrowserGrant | null) => {
    if (!grant) return [];
    const requested = siteRequests.get(grant.id) ?? [];
    const open = requested.filter(
      (origin) => !grant.allowedOrigins.includes(origin),
    );
    if (open.length !== requested.length) siteRequests.set(grant.id, open);
    return open;
  };
  const update = (patch: Partial<BrowserControlState>) => {
    if (!alive) return;
    state = { ...state, ...patch };
    for (const listener of listeners) listener();
  };
  const belongs = (grant: BrowserGrant) =>
    grant.businessId === businessId &&
    grant.state === "active" &&
    grant.tabIds.includes(tabId);
  const safePending = (items: readonly BrowserConfirmation[]) =>
    items
      .filter(
        (item) => item.tabId === tabId && item.grantId === state.grant?.id,
      )
      .slice(0, 8)
      .map((item) => ({
        ...item,
        summary: sanitizeUntrusted(redactText(item.summary, 300), 300),
      }));
  const mergeLog = (...groups: readonly BrowserActionEntry[][]) => {
    const records = new Map<number, BrowserActionEntry>();
    for (const entry of groups.flat()) {
      if (entry.tabId !== tabId || !Number.isFinite(entry.seq)) continue;
      records.set(entry.seq, {
        seq: entry.seq,
        ts: entry.ts,
        tabId,
        tool: redactText(entry.tool, 80),
        status: redactText(entry.status, 40),
        summary: sanitizeUntrusted(redactText(entry.summary, 300), 300),
      });
    }
    return [...records.values()].sort((a, b) => a.seq - b.seq).slice(-50);
  };

  async function refresh() {
    if (!alive) return;
    if (refreshPromise) {
      refreshAgain = true;
      return refreshPromise;
    }
    const session = lifetime;
    const live = () => alive && session === lifetime;
    const job = (async () => {
      for (let attempt = 0; attempt < 3 && live(); attempt += 1) {
        refreshAgain = false;
        const version = revision;
        try {
          const status = await api.status(tabId || undefined);
          if (!live()) return;
          if (version !== revision) {
            refreshAgain = true;
            continue;
          }
          if (!status.enabled) {
            update({ enabled: false, loading: false });
            return;
          }
          update({
            enabled: true,
            defaultAccess: status.defaultAccess === true,
          });
          const [grants, pending, log, sendOrigins] = await Promise.all([
            api.grants(),
            api.pending(),
            api.log({ tabId, limit: 50 }),
            businessId ? sendRules.list(businessId) : Promise.resolve([]),
          ]);
          if (!live()) return;
          if (version !== revision) {
            refreshAgain = true;
            continue;
          }
          const grant = grants.find(belongs) ?? null;
          update({
            grant,
            loading: false,
            error: null,
            recoveryRequired: status.recoveryRequired === true,
          });
          update({
            pending: safePending(pending),
            log: mergeLog(log, [...state.log]),
            sendOrigins: [...sendOrigins],
            requestedSites: awaitingApproval(grant),
          });
          if (!refreshAgain) return;
        } catch {
          if (!live()) return;
          update({
            loading: false,
            error: "Browser controls could not be refreshed. Try again.",
          });
          return;
        }
      }
      if (!live()) return;
      update({
        loading: false,
        error: "Browser permissions changed during refresh. Try again.",
      });
    })().finally(() => {
      if (refreshPromise === job) refreshPromise = null;
    });
    refreshPromise = job;
    return job;
  }

  function event(event: BrowserBrokerEvent) {
    if (!alive) return;
    if (event.type === "control-recovery" && event.tabId === tabId) {
      revision += 1;
      if (refreshPromise) refreshAgain = true;
      update({ recoveryRequired: event.required });
      return;
    }
    if (event.type === "agent-action") {
      update({ log: mergeLog([...state.log], [event.entry]) });
      return;
    }
    if (event.type === "grant-changed") {
      revision += 1;
      if (event.state !== "active") siteRequests.delete(event.grantId);
      if (event.grantId === state.grant?.id && event.state !== "active")
        update({ grant: null, pending: [], requestedSites: [] });
      void refresh();
      return;
    }
    if (event.type === "confirmation-requested" && event.tabId === tabId) {
      revision += 1;
      if (event.grantId === state.grant?.id)
        update({
          pending: safePending([
            ...state.pending.filter((item) => item.actionId !== event.actionId),
            event,
          ]),
        });
      else void refresh();
    } else if (event.type === "confirmation-resolved") {
      if (event.grantId === state.grant?.id || refreshPromise) {
        revision += 1;
        update({
          pending: state.pending.filter(
            (item) => item.actionId !== event.actionId,
          ),
        });
        if (refreshPromise) refreshAgain = true;
      }
    } else if (
      event.type === "origin-approval-requested" &&
      event.tabId === tabId
    ) {
      const origin = browserApprovalOrigin(event.origin);
      if (!origin) return;
      if (
        event.grantId === state.grant?.id &&
        state.grant.allowedOrigins.includes(origin)
      )
        return;
      const sites = siteRequests.get(event.grantId) ?? [];
      if (sites.includes(origin)) return;
      if (siteRequests.size >= 8 && !siteRequests.has(event.grantId)) {
        const oldest = siteRequests.keys().next().value;
        if (oldest) siteRequests.delete(oldest);
      }
      const next = [...sites, origin].slice(-5);
      siteRequests.set(event.grantId, next);
      if (event.grantId === state.grant?.id) update({ requestedSites: next });
    }
  }

  async function run<T>(
    name: string,
    action: () => Promise<T>,
    priority = false,
  ): Promise<T> {
    if (!alive || (state.busy && !priority))
      throw new Error("Browser controls are busy");
    const session = lifetime;
    const id = ++operationId;
    update({ busy: name, error: null, ...(priority ? { pending: [] } : {}) });
    try {
      const result = await action();
      if (alive && session === lifetime && id === operationId) await refresh();
      return result;
    } catch (error) {
      if (alive && session === lifetime && id === operationId) {
        await refresh();
        update({
          error: "The browser control could not be completed. Try again.",
        });
      }
      throw error;
    } finally {
      if (alive && session === lifetime && id === operationId)
        update({ busy: null });
    }
  }

  return {
    getSnapshot: () => state,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    start() {
      if (started && alive) return refreshPromise ?? Promise.resolve();
      alive = true;
      started = true;
      const session = ++lifetime;
      siteRequests.clear();
      update({
        grant: null,
        pending: [],
        requestedSites: [],
        log: [],
        busy: null,
        loading: true,
        recoveryRequired: false,
        error: null,
      });
      unsubscribe = api.onEvent((message) => {
        if (alive && session === lifetime) event(message);
      });
      unsubscribeSendRules = sendRules.onChange((change) => {
        if (alive && session === lifetime && change.businessId === businessId) {
          revision += 1;
          if (refreshPromise) refreshAgain = true;
          update({ sendOrigins: [...change.origins] });
        }
      });
      return refresh();
    },
    refresh,
    dispose() {
      alive = false;
      started = false;
      lifetime += 1;
      operationId += 1;
      refreshPromise = null;
      refreshAgain = false;
      unsubscribe();
      unsubscribeSendRules();
    },
    approve(agentId: string, origin: string) {
      const site = browserApprovalOrigin(origin);
      if (
        !taskId ||
        !communityOrigin ||
        !site ||
        state.grant ||
        state.recoveryRequired
      )
        return Promise.reject(
          new Error("No browser task is ready for approval"),
        );
      return run("approve", () =>
        api.grant({
          agentId,
          taskId,
          communityOrigin,
          businessId,
          tabId,
          allowedOrigins: [site],
          ttlMs: 15 * 60_000,
        }),
      );
    },
    recoverControl() {
      return run("recover", () => api.recoverControl(tabId), true);
    },
    stop() {
      const grant = state.grant;
      return grant
        ? run("stop", () => api.revoke(grant.id), true)
        : Promise.resolve();
    },
    takeOver() {
      const grant = state.grant;
      if (!grant) return Promise.resolve();
      // Under default access the person takes back this tab; the agent keeps
      // its others. A grant the person made is one tab, so it simply ends.
      return run(
        "take-over",
        async () => {
          if (grant.defaultAccess) await api.releaseTab(grant.id, tabId);
          else await api.takeOver(grant.id);
        },
        true,
      );
    },
    allowSite(origin: string) {
      const grant = state.grant;
      const site = browserApprovalOrigin(origin);
      if (!grant || !site || !state.requestedSites.includes(site))
        return Promise.reject(new Error("No site is awaiting approval"));
      const session = lifetime;
      return run("site", async () => {
        const result = await api.approveOrigin(grant.id, site);
        if (alive && session === lifetime && state.grant?.id === grant.id) {
          const remaining = state.requestedSites.filter(
            (value) => value !== site,
          );
          siteRequests.set(grant.id, remaining);
          update({ requestedSites: remaining });
        }
        return result;
      });
    },
    removeSendOrigin(origin: string) {
      if (!state.sendOrigins.includes(origin))
        return Promise.reject(new Error("No send rule exists for this site"));
      return run("send-rule", async () => {
        const origins = await sendRules.remove(businessId, origin);
        update({ sendOrigins: [...origins] });
        return origins;
      });
    },
    confirm(actionId: string, approve: boolean, rememberSendOrigin?: string) {
      const pending = state.pending.find((item) => item.actionId === actionId);
      if (!pending)
        return Promise.reject(new Error("No action is awaiting confirmation"));
      if (rememberSendOrigin && pending.sendRuleOrigin !== rememberSendOrigin)
        return Promise.reject(
          new Error("This send rule does not match the action"),
        );
      return run("confirm", async () => {
        const result = approve
          ? rememberSendOrigin
            ? await sendRules.confirmSend(
                actionId,
                businessId,
                rememberSendOrigin,
              )
            : await api.confirm(actionId)
          : await api.reject(actionId);
        if (!result.resolved)
          throw new Error("The action is no longer awaiting confirmation");
        if (rememberSendOrigin)
          update({ sendOrigins: [...(await sendRules.list(businessId))] });
        return result;
      });
    },
    chooseUpload() {
      const grant = state.grant;
      return grant
        ? run("upload", () => api.chooseUpload(grant.id))
        : Promise.resolve();
    },
  };
}
