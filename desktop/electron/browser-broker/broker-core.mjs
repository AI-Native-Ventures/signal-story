import { BROWSER_APPROVAL_GUIDANCE } from "./approval-guidance.mjs";
import { randomUUID } from "node:crypto";
import { createActionLog, summarizeToolArgs } from "./action-log.mjs";
import {
  classifyAction,
  confirmationSummary,
  isCredentialField,
  isPaymentLinkCreateControl,
} from "./classifier.mjs";
import {
  redactUrl,
  sanitizeBlock,
  sanitizeUntrusted,
  wrapUntrusted,
} from "./redaction.mjs";
import { DRIVER_ERROR_CODES, isDriverError } from "./driver-errors.mjs";
import { buildSnapshot, createRefRegistry } from "./snapshot.mjs";
import {
  DEFAULT_WAIT_MS,
  MAX_WAIT_MS,
  isToolName,
  toolDescriptors,
  validateToolInput,
} from "./tool-definitions.mjs";
import { guardNavigation, checkUrl, originOf } from "./url-policy.mjs";

/**
 * Broker core: the only place agent tool calls are executed. It is pure with
 * respect to the browser: everything that touches a page goes through the
 * injected `driver`, so the whole gating order is unit tested with a fake.
 *
 * Gating order for every call
 *   1. authenticate the capability token (grant active, not expired)
 *   2. validate the arguments strictly
 *   3. serialize per grant (bounded queue)
 *   4. resolve the tab (bound to the grant, same business, not human owned)
 *   5. the page origin must be approved (the agent never reads other pages)
 *   6. element actions: resolve the ref, describe the element, classify,
 *      deny or park for the person's confirmation, then re-verify the element
 *   7. fence check immediately before the driver acts and again before the
 *      result is returned (a revoke mid task discards the result)
 *
 * Page derived text is wrapped as untrusted data. Nothing here reads page
 * text to decide anything.
 */

export class BrokerError extends Error {
  constructor(code, message, extra = {}) {
    super(message ?? MESSAGES[code] ?? code);
    this.name = "BrokerError";
    this.code = code;
    this.extra = extra;
  }
}

const MESSAGES = {
  no_grant: BROWSER_APPROVAL_GUIDANCE,
  grant_expired: "The browser grant has expired.",
  grant_revoked: "The browser grant was revoked or taken over by the person.",
  fenced: "The action was cancelled because access changed.",
  origin_denied: "That site is not allowed.",
  origin_approval_required: "The person must approve this site first.",
  private_network_denied:
    "Local and private network addresses are not allowed.",
  scheme_denied: "Only http and https pages are allowed.",
  confirmation_required:
    "The person must confirm this action but cannot be asked right now.",
  confirmation_denied: "The person did not confirm the action.",
  stale_ref: "That element reference is out of date. Take a new snapshot.",
  not_found: "No such tab for this task.",
  credential_field: "The person enters credentials and payment details.",
  secret_in_text: "Text that looks like a secret cannot be typed into a page.",
  use_upload_tool: "File choosers open through browser_upload.",
  timeout: "The page did not respond in time.",
  tab_limit: "Too many tabs for this task.",
  tab_busy: "Another AI employee is using that tab.",
  person_active:
    "The person is using that tab right now. Try again in a few seconds.",
  invalid_input: "Invalid input.",
  busy: "Another browser action is still running for this task.",
  too_large: "The result was too large.",
  driver_error: "The browser could not complete the action.",
  dns_failed: "The site could not be resolved.",
};

const ENDING_EVENTS = new Set(["revoked", "expired", "taken-over"]);
const SEND_RULE_REASON_CODES = new Set([
  "send_or_post",
  "enter_submit",
  "enter_submit_no_form",
]);
const FENCE_CODES = new Set([
  "fenced",
  "grant_revoked",
  "grant_expired",
  "no_grant",
]);
const DENIED_CODES = new Set([
  "credential_field",
  "secret_in_text",
  "use_upload_tool",
  "scheme_denied",
  "private_network_denied",
  "origin_denied",
  "origin_approval_required",
  "confirmation_required",
]);

const fail = (code, message, extra = {}) => ({
  ok: false,
  code,
  message: message ?? MESSAGES[code] ?? "Browser action failed.",
  ...extra,
});

const approvedAboutBlank = (url) => url === "about:blank" || url === "";

/**
 * The same site under another spelling of its address. Sites that differ only
 * by a leading "www." (same scheme and port) are one site to the person:
 * linkedin.com sends everyone to www.linkedin.com. A site approved over plain
 * http may also upgrade itself to https on the standard ports, since the
 * agent asked for it and the upgrade only makes the connection safer. Never
 * the other way round: an approved https site does not fall back to http.
 */
function isSameSite(origin, approvedOrigins) {
  let wanted;
  try {
    wanted = new URL(origin);
  } catch {
    return false;
  }
  const bare = (host) => host.replace(/^www\./u, "");
  return approvedOrigins.some((entry) => {
    try {
      const known = new URL(entry);
      if (bare(known.hostname) !== bare(wanted.hostname)) return false;
      if (known.protocol === wanted.protocol && known.port === wanted.port)
        return true;
      return (
        known.protocol === "http:" &&
        wanted.protocol === "https:" &&
        known.port === "" &&
        wanted.port === ""
      );
    } catch {
      return false;
    }
  });
}

function describeHash(described) {
  const element = described?.element ?? {};
  return JSON.stringify([
    element.role,
    element.name,
    element.inputType,
    element.buttonType,
    element.href,
    described?.form?.action,
    described?.form?.fields?.length,
  ]);
}

/** After the person acts in a tab the agent leaves it alone for this long. */
export const HUMAN_QUIET_MS = 4_000;

export function createBroker({
  capabilities,
  driver,
  log = createActionLog(),
  resolver,
  now = Date.now,
  confirmationTimeoutMs = 120_000,
  maxQueue = 4,
  maxScreenshotBytes = 2 * 1024 * 1024,
  maxActionMs = 60_000,
  controlTimeoutMs = 5_000,
  isSendWithoutAsking = async () => false,
} = {}) {
  const registries = new Map();
  const documentIds = new Map();
  const controllers = new Map();
  const queues = new Map();
  const pending = new Map();
  const openedTabs = new Map();
  const uploads = new Map();
  const listeners = new Set();
  const approvalNotices = new Map();
  // One record per main-owned native tab, bounded by the host's tab limit.
  // Failed or hung work is retained until a person retries or the tab closes.
  const controlReleases = new Map();

  function emit(type, payload = {}) {
    for (const listener of [...listeners]) {
      try {
        listener({ type, ...payload });
      } catch {
        // An observer must never break a tool call.
      }
    }
  }

  function registryFor(tabId) {
    let registry = registries.get(tabId);
    if (!registry) {
      registry = createRefRegistry();
      registries.set(tabId, registry);
    }
    return registry;
  }

  function record(grant, tool, args, status, started, extra = {}) {
    const entry = log.append({
      grantId: grant?.id,
      agentId: grant?.agentId,
      taskId: grant?.taskId,
      businessId: grant?.businessId,
      tabId: typeof args?.tab === "string" ? args.tab : undefined,
      tool,
      status,
      durationMs: now() - started,
      args: summarizeToolArgs(tool, args),
      ...extra,
    });
    emit("agent-action", { entry });
    return entry;
  }

  function noticeOrigin(grant, tabId, origin, url) {
    const key = `${grant.id}|${tabId}|${origin}`;
    const last = approvalNotices.get(key) ?? 0;
    if (now() - last < 5_000) return;
    approvalNotices.set(key, now());
    if (approvalNotices.size > 200) approvalNotices.clear();
    emit("origin-approval-requested", {
      grantId: grant.id,
      tabId,
      origin,
      url: redactUrl(url),
    });
  }

  // ---- grant lifecycle -------------------------------------------------

  function releaseTabControl(tabId, grant) {
    const entry = {
      tabId,
      grant,
      settled: false,
      failed: false,
      reported: false,
      job: null,
    };
    controlReleases.set(tabId, entry);
    const begin = (operation) => {
      try {
        return Promise.resolve(operation());
      } catch (error) {
        return Promise.reject(error);
      }
    };
    const attempts = [
      begin(() => driver.stopTab?.(tabId)),
      begin(() => driver.setControl?.(tabId, "human")),
    ];
    entry.job = Promise.allSettled(attempts).then((results) => {
      if (controlReleases.get(tabId) !== entry) return;
      entry.settled = true;
      entry.failed = results.some((result) => result.status === "rejected");
      if (entry.failed) reportControlFailure(entry);
      else {
        controlReleases.delete(tabId);
        emit("control-recovery", { tabId, required: false });
      }
    });
    return entry;
  }

  function reportControlFailure(entry) {
    if (controlReleases.get(entry.tabId) !== entry || entry.reported) return;
    entry.reported = true;
    record(
      entry.grant,
      "browser_control",
      { tab: entry.tabId },
      "error",
      now(),
      {
        code: "control_recovery_required",
        summary: "Browser access revoked; native control recovery required.",
      },
    );
    emit("control-recovery", { tabId: entry.tabId, required: true });
  }

  async function awaitControlRelease(entry) {
    if (controlReleases.get(entry.tabId) !== entry) return;
    let timer;
    try {
      await Promise.race([
        entry.job,
        new Promise((_, reject) => {
          timer = setTimeout(() => {
            reportControlFailure(entry);
            reject(
              new BrokerError(
                "driver_error",
                "Browser control recovery is required.",
              ),
            );
          }, controlTimeoutMs);
        }),
      ]);
      if (controlReleases.get(entry.tabId) === entry && entry.failed)
        throw new BrokerError(
          "driver_error",
          "Browser control recovery is required.",
        );
    } finally {
      clearTimeout(timer);
    }
  }

  async function recoverControl(tabId) {
    let entry = controlReleases.get(tabId);
    if (!entry) return;
    // A timed-out operation may still complete. Never duplicate it or grant
    // new control while that old native operation could overwrite the owner.
    if (entry.settled && entry.failed)
      entry = releaseTabControl(tabId, entry.grant);
    await awaitControlRelease(entry);
  }

  function endGrant(event) {
    const grant = capabilities.getGrant(event.grantId);
    for (const controller of controllers.get(event.grantId) ?? [])
      controller.abort();
    for (const [actionId, entry] of pending) {
      if (entry.grantId === event.grantId) settle(actionId, "fenced");
    }
    for (const [uploadId, upload] of uploads) {
      if (upload.grantId === event.grantId) uploads.delete(uploadId);
    }
    for (const tabId of grant?.tabIds ?? []) {
      releaseTabControl(tabId, grant);
    }
    for (const tabId of grant?.tabIds ?? []) {
      // Element references never outlive the grant that created them.
      registries.delete(tabId);
      documentIds.delete(tabId);
    }
    openedTabs.delete(event.grantId);
    queues.delete(event.grantId);
    emit("grant-changed", {
      grantId: event.grantId,
      state: event.state,
      reason: event.reason,
    });
  }

  capabilities.onChange((event) => {
    if (ENDING_EVENTS.has(event.type)) endGrant(event);
    else
      emit("grant-changed", {
        grantId: event.grantId,
        state: event.state,
        change: event.type,
      });
  });

  // ---- confirmation parking ---------------------------------------------

  function settle(actionId, outcome) {
    const entry = pending.get(actionId);
    if (!entry) return false;
    pending.delete(actionId);
    clearTimeout(entry.timer);
    entry.resolve(outcome);
    emit("confirmation-resolved", {
      actionId,
      grantId: entry.grantId,
      outcome,
    });
    return true;
  }

  async function requestConfirmation(
    ctx,
    { tabId, summary, result, paymentLinkStep, sendRuleOrigin },
  ) {
    if (listeners.size === 0) throw new BrokerError("confirmation_required");
    const actionId = randomUUID();
    const outcome = await new Promise((resolve) => {
      const timer = setTimeout(
        () => settle(actionId, "timeout"),
        confirmationTimeoutMs,
      );
      timer.unref?.();
      pending.set(actionId, {
        grantId: ctx.grant.id,
        tabId,
        resolve,
        timer,
        summary,
        category: result.category,
        ...(sendRuleOrigin ? { sendRuleOrigin } : {}),
        ...(paymentLinkStep ? { paymentLinkStep } : {}),
        expiresAt: now() + confirmationTimeoutMs,
      });
      void Promise.resolve()
        .then(() => driver.setControl?.(tabId, "agent-awaiting-confirmation"))
        .catch(() => {
          settle(actionId, "control_unavailable");
          capabilities.revoke(ctx.grant.id, "native control unavailable");
        });
      emit("confirmation-requested", {
        actionId,
        grantId: ctx.grant.id,
        tabId,
        summary,
        category: result.category,
        reasons: result.reasons.map((reason) => reason.code),
        ...(sendRuleOrigin ? { sendRuleOrigin } : {}),
        ...(paymentLinkStep ? { paymentLinkStep } : {}),
        expiresAt: now() + confirmationTimeoutMs,
      });
      ctx.signal.addEventListener("abort", () => settle(actionId, "fenced"), {
        once: true,
      });
    });
    if (capabilities.getGrant(ctx.grant.id)?.state === "active") {
      try {
        await driver.setControl?.(tabId, "agent");
      } catch (error) {
        capabilities.revoke(ctx.grant.id, "native control unavailable");
        throw error;
      }
    }
    if (outcome === "approved") return;
    if (outcome === "fenced") {
      ctx.check();
      throw new BrokerError(
        "fenced",
        "The page changed while waiting for confirmation.",
      );
    }
    throw new BrokerError("confirmation_denied");
  }

  function browserPaymentLinkStep(input, pageUrl) {
    let url;
    try {
      url = new URL(pageUrl);
    } catch {
      return null;
    }
    if (
      !["http:", "https:"].includes(url.protocol) ||
      url.username ||
      url.password
    )
      return null;
    const labelParts = [input.element?.name, input.element?.text]
      .map((value) => sanitizeUntrusted(value, 160))
      .filter((value, index, all) => value && all.indexOf(value) === index);
    return {
      host: url.hostname.toLowerCase(),
      url: `${url.origin}${url.pathname}`,
      label: sanitizeUntrusted(labelParts.join(" "), 256),
      kind: "create",
    };
  }

  // ---- shared helpers ----------------------------------------------------

  function makeContext(token, grant) {
    const controller = new AbortController();
    const set = controllers.get(grant.id) ?? new Set();
    set.add(controller);
    controllers.set(grant.id, set);
    const ctx = {
      token,
      grant,
      controller,
      timedOut: false,
      signal: controller.signal,
      fence: capabilities.fence(token),
      refresh() {
        ctx.fence = capabilities.fence(token);
      },
      check() {
        const verdict = ctx.fence?.check() ?? { ok: false, code: "no_grant" };
        if (!verdict.ok) throw new BrokerError(verdict.code);
        if (controller.signal.aborted) throw new BrokerError("fenced");
      },
      release() {
        set.delete(controller);
        if (set.size === 0) controllers.delete(grant.id);
      },
    };
    return ctx;
  }

  async function resolveTab(ctx, tabId) {
    ctx.check();
    let authorized = capabilities.authorize(ctx.token, { tabId });
    if (
      !authorized.ok &&
      authorized.code === "tab_denied" &&
      ctx.grant.defaultAccess
    ) {
      await adoptTab(ctx, tabId);
      authorized = capabilities.authorize(ctx.token, { tabId });
    }
    if (!authorized.ok)
      throw new BrokerError(
        authorized.code === "tab_denied" ? "not_found" : authorized.code,
      );
    const info = await driver.getTab(tabId);
    if (
      !info ||
      info.businessId !== ctx.grant.businessId ||
      (info.clientId ?? null) !== ctx.grant.clientId
    )
      throw new BrokerError("not_found");
    if (info.controlOwner === "human")
      throw new BrokerError("fenced", "The person is controlling this tab.");
    ctx.check();
    return info;
  }

  function requireApprovedPage(ctx, tabId, info) {
    if (approvedAboutBlank(info.url)) return;
    const authorized = capabilities.authorize(ctx.token, {
      tabId,
      url: info.url,
    });
    if (authorized.ok) return;
    if (authorized.code === "origin_approval_required") {
      noticeOrigin(ctx.grant, tabId, authorized.origin, info.url);
      throw new BrokerError("origin_approval_required", undefined, {
        origin: authorized.origin,
      });
    }
    throw new BrokerError(authorized.code);
  }

  async function approvedNavigationTarget(ctx, tabId, url) {
    const checked = checkUrl(url, {
      privateExceptions: ctx.grant.privateExceptions,
    });
    if (!checked.ok) throw new BrokerError(checked.code, checked.reason);
    if (ctx.grant.defaultAccess) {
      // The owner's own agent asked for this address itself, in a browser the
      // owner is watching, and it passed the address rules above. Pages that
      // send the browser elsewhere are not covered: see checkNavigationSync.
      try {
        capabilities.approveOrigin(ctx.grant.id, checked.url);
      } catch {
        // Too many sites for one task: the normal approval path asks instead.
      }
    }
    const authorized = capabilities.authorize(ctx.token, { url: checked.url });
    if (!authorized.ok) {
      if (authorized.code === "origin_approval_required") {
        noticeOrigin(ctx.grant, tabId ?? "new", authorized.origin, checked.url);
        throw new BrokerError("origin_approval_required", undefined, {
          origin: authorized.origin,
        });
      }
      throw new BrokerError(authorized.code);
    }
    const guarded = await guardNavigation(checked.url, {
      resolver,
      privateExceptions: ctx.grant.privateExceptions,
    });
    if (!guarded.ok) throw new BrokerError(guarded.code, guarded.reason);
    ctx.check();
    return guarded;
  }

  function entryFor(tabId, ref) {
    const entry = registryFor(tabId).resolve(ref);
    if (!entry) throw new BrokerError("stale_ref");
    return entry;
  }

  function tabView(info, grant) {
    return {
      id: info.id,
      url: redactUrl(info.url),
      title: sanitizeUntrusted(info.title ?? "", 120),
      loading: Boolean(info.loading),
      primary: grant.primaryTabId === info.id,
    };
  }

  /**
   * Under default access a task can take over any work area tab of its own
   * business that the person has not marked private: the person's, or one an
   * agent opened for another task. One agent controls a tab at a time, and the
   * person's own use of it always wins (see `notifyHumanInput`).
   */
  async function adoptTab(ctx, tabId) {
    const info = await driver.getTab(tabId);
    if (
      !info ||
      info.private ||
      info.businessId !== ctx.grant.businessId ||
      (info.clientId ?? null) !== ctx.grant.clientId
    )
      throw new BrokerError("not_found");
    const holder = capabilities.grantForTab(tabId);
    if (holder && holder.id !== ctx.grant.id) throw new BrokerError("tab_busy");
    if (
      Number.isFinite(info.humanInputAt) &&
      now() - info.humanInputAt < HUMAN_QUIET_MS
    )
      throw new BrokerError("person_active");
    if (!approvedAboutBlank(info.url)) {
      // The site is already open in the owner's own browser, in their own
      // business: the address rules still apply, nothing else is asked.
      const checked = checkUrl(info.url, {
        privateExceptions: ctx.grant.privateExceptions,
      });
      if (!checked.ok) throw new BrokerError(checked.code, checked.reason);
      try {
        capabilities.approveOrigin(ctx.grant.id, checked.url);
      } catch {
        throw new BrokerError("origin_approval_required", undefined, {
          origin: checked.origin,
        });
      }
    }
    try {
      capabilities.bindTab(ctx.grant.id, tabId, { adopted: true });
    } catch (error) {
      throw new BrokerError(error?.code ?? "tab_limit");
    }
    ctx.refresh();
    try {
      await driver.setControl?.(tabId, "agent");
    } catch (error) {
      capabilities.releaseTab(ctx.grant.id, tabId, "control unavailable");
      throw error;
    }
    ctx.check();
  }

  /** Hand one tab back: the grant lives on, the agent just loses that page. */
  function handBack(grant, tabId, reason) {
    if (!capabilities.releaseTab(grant.id, tabId, reason)) return false;
    registries.delete(tabId);
    documentIds.delete(tabId);
    for (const [actionId, entry] of pending) {
      if (entry.tabId === tabId) settle(actionId, "fenced");
    }
    releaseTabControl(tabId, grant);
    return true;
  }

  async function pageFinal(ctx, tabId) {
    const info = await driver.getTab(tabId);
    if (info && !approvedAboutBlank(info.url)) {
      const authorized = capabilities.authorize(ctx.token, {
        tabId,
        url: info.url,
      });
      if (!authorized.ok && authorized.code === "origin_approval_required") {
        noticeOrigin(ctx.grant, tabId, authorized.origin, info.url);
        throw new BrokerError("origin_approval_required", undefined, {
          origin: authorized.origin,
        });
      }
    }
    return info;
  }

  function blocked(result) {
    if (result?.blocked)
      throw new BrokerError(
        result.blocked.code ?? "origin_approval_required",
        undefined,
        {
          origin: result.blocked.origin,
        },
      );
  }

  /** Resolve, describe, classify and (if needed) park for confirmation. */
  async function guardedElementAction(
    ctx,
    args,
    action,
    { text, submit } = {},
  ) {
    const info = await resolveTab(ctx, args.tab);
    requireApprovedPage(ctx, args.tab, info);
    const registry = registryFor(args.tab);
    const entry = entryFor(args.tab, args.ref);
    const generation = registry.generation;
    const described = await driver.describe(args.tab, entry.backendNodeId, {
      signal: ctx.signal,
    });
    ctx.check();
    if (!described) {
      registry.forget(args.ref);
      throw new BrokerError("stale_ref");
    }
    const origin = originOf(info.url) ?? "";
    const input = {
      action,
      element: described.element ?? {},
      form: described.form ?? null,
      page: { origin },
      submit,
      text,
    };
    const verdict = classifyAction(input);
    if (verdict.decision === "deny") {
      const code = verdict.reasons[0]?.code ?? "invalid_input";
      throw new BrokerError(
        code === "external_protocol_link" ? "scheme_denied" : code,
      );
    }
    const paymentLinkConfirmation =
      verdict.decision === "confirm" &&
      action === "click" &&
      isPaymentLinkCreateControl(input.element) &&
      verdict.reasons.length === 1 &&
      verdict.reasons[0]?.code === "payment_link_create";
    const recheckDescribedElement = async () => {
      ctx.check();
      if (registryFor(args.tab).generation !== generation)
        throw new BrokerError(
          "fenced",
          "The page changed while waiting for confirmation.",
        );
      const again = await driver.describe(args.tab, entry.backendNodeId, {
        signal: ctx.signal,
      });
      ctx.check();
      if (!again || describeHash(again) !== describeHash(described))
        throw new BrokerError(
          "fenced",
          "The element changed while waiting for confirmation.",
        );
      const fresh = await driver.getTab(args.tab);
      if (!fresh || fresh.controlOwner === "human")
        throw new BrokerError("fenced");
      requireApprovedPage(ctx, args.tab, fresh);
      return fresh;
    };

    if (verdict.decision === "confirm") {
      const sendRuleAction =
        action === "click" || (action === "type" && submit === true);
      const sendOnlyReasons =
        verdict.reasons.length > 0 &&
        verdict.reasons.every((reason) =>
          SEND_RULE_REASON_CODES.has(reason.code),
        );
      const sendRuleEligible =
        sendRuleAction &&
        action !== "upload" &&
        !(action === "type" && isCredentialField(input.element)) &&
        sendOnlyReasons &&
        origin !== "";
      const sendRuleEnabled =
        sendRuleEligible &&
        (await isSendWithoutAsking(ctx.grant.businessId, origin)) === true;
      if (sendRuleEnabled) ctx.sendWithoutAskingOrigin = origin;
      const paymentLinkStep = paymentLinkConfirmation
        ? browserPaymentLinkStep(input, info.url)
        : undefined;
      if (!sendRuleEnabled)
        await requestConfirmation(ctx, {
          tabId: args.tab,
          summary: confirmationSummary(input, verdict),
          result: verdict,
          ...(paymentLinkStep ? { paymentLinkStep } : {}),
          ...(sendRuleEligible ? { sendRuleOrigin: origin } : {}),
        });
      await recheckDescribedElement();
    }
    ctx.check();
    return { info, entry, origin, described, generation };
  }

  // ---- tools ---------------------------------------------------------------

  const TOOL_IMPL = {
    async browser_connect(ctx) {
      const tabId = ctx.grant.primaryTabId;
      const info = await resolveTab(ctx, tabId);
      requireApprovedPage(ctx, tabId, info);
      return {
        connected: true,
        primaryTab: tabView(info, ctx.grant),
        approvedSites: [...ctx.grant.allowedOrigins],
        expiresAt: ctx.grant.expiresAt,
      };
    },

    async browser_tabs(ctx) {
      if (ctx.grant.defaultAccess && driver.listTabs) {
        const infos = await driver.listTabs(
          ctx.grant.businessId,
          ctx.grant.clientId,
        );
        return {
          tabs: infos
            .filter(
              (info) =>
                !info.private &&
                info.businessId === ctx.grant.businessId &&
                (info.clientId ?? null) === ctx.grant.clientId,
            )
            .map((info) => {
              const holder = capabilities.grantForTab(info.id);
              return {
                ...tabView(info, ctx.grant),
                // The page the person is looking at right now.
                shown: Boolean(info.attached && info.visible),
                control: holder
                  ? holder.id === ctx.grant.id
                    ? "you"
                    : "another AI employee"
                  : "free",
              };
            }),
        };
      }
      const tabs = [];
      for (const tabId of ctx.grant.tabIds) {
        const info = await driver.getTab(tabId);
        if (info && info.businessId === ctx.grant.businessId)
          tabs.push(tabView(info, ctx.grant));
      }
      return { tabs };
    },

    async browser_open(ctx, args) {
      const target = await approvedNavigationTarget(ctx, undefined, args.url);
      // The tab the app made for this task is still empty: use it, so the
      // person watches the page load where they are already looking.
      if (ctx.grant.defaultAccess && ctx.grant.primaryTabId) {
        const home = await driver.getTab(ctx.grant.primaryTabId);
        if (
          home &&
          approvedAboutBlank(home.url) &&
          !openedTabs.get(ctx.grant.id)?.size
        ) {
          // A home page the person is using, or another task holds, is left
          // alone: the page opens in a new tab of its own instead.
          const primary = await resolveTab(ctx, home.id).catch((error) => {
            if (
              error instanceof BrokerError &&
              ["person_active", "tab_busy", "not_found"].includes(error.code)
            )
              return null;
            throw error;
          });
          if (primary) {
            const result = await driver.navigate(primary.id, target.url, {
              pinned: target.pinned,
              signal: ctx.signal,
              check: ctx.check,
            });
            blocked(result);
            return {
              tab: tabView(await driver.getTab(primary.id), ctx.grant),
            };
          }
        }
      }
      const created = await driver.openTab({
        businessId: ctx.grant.businessId,
        clientId: ctx.grant.clientId,
        primaryTabId: ctx.grant.primaryTabId,
        pinned: target.pinned,
        signal: ctx.signal,
      });
      try {
        capabilities.bindTab(ctx.grant.id, created.id);
      } catch (error) {
        await driver.closeTab(created.id);
        throw new BrokerError(error?.code ?? "tab_limit");
      }
      ctx.refresh();
      const set = openedTabs.get(ctx.grant.id) ?? new Set();
      set.add(created.id);
      openedTabs.set(ctx.grant.id, set);
      await driver.setControl?.(created.id, "agent");
      ctx.check();
      const result = await driver.navigate(created.id, target.url, {
        signal: ctx.signal,
        check: ctx.check,
      });
      blocked(result);
      return { tab: tabView(await driver.getTab(created.id), ctx.grant) };
    },

    async browser_close(ctx, args) {
      // The person's tabs, and tabs other tasks opened, are never closed here.
      if (!openedTabs.get(ctx.grant.id)?.has(args.tab))
        throw new BrokerError(
          "invalid_input",
          "Only tabs opened by this task can be closed.",
        );
      await resolveTab(ctx, args.tab);
      await driver.closeTab(args.tab);
      capabilities.unbindTab(ctx.grant.id, args.tab);
      openedTabs.get(ctx.grant.id)?.delete(args.tab);
      registries.delete(args.tab);
      ctx.refresh();
      return { closed: true };
    },

    async browser_navigate(ctx, args) {
      const info = await resolveTab(ctx, args.tab);
      let result;
      if (args.url !== undefined) {
        const target = await approvedNavigationTarget(ctx, args.tab, args.url);
        ctx.check();
        result = await driver.navigate(args.tab, target.url, {
          pinned: target.pinned,
          signal: ctx.signal,
          check: ctx.check,
        });
      } else {
        requireApprovedPage(ctx, args.tab, info);
        ctx.check();
        result = await driver.history(args.tab, args.action, {
          signal: ctx.signal,
          check: ctx.check,
        });
      }
      blocked(result);
      const after = await pageFinal(ctx, args.tab);
      return { tab: tabView(after ?? info, ctx.grant) };
    },

    async browser_snapshot(ctx, args) {
      const info = await resolveTab(ctx, args.tab);
      requireApprovedPage(ctx, args.tab, info);
      const raw = await driver.snapshot(args.tab, { signal: ctx.signal });
      ctx.check();
      const registry = registryFor(args.tab);
      if (
        raw.documentId !== undefined &&
        documentIds.get(args.tab) !== raw.documentId
      ) {
        if (documentIds.has(args.tab)) registry.reset();
        documentIds.set(args.tab, raw.documentId);
      }
      const after = await pageFinal(ctx, args.tab);
      const built = buildSnapshot({
        nodes: raw.nodes,
        extras: raw.extras,
        registry,
        url: raw.url ?? after?.url ?? info.url,
        title: raw.title ?? info.title,
        text: args.text === false ? "none" : "inline",
        maxChars: args.maxChars,
      });
      const origin = originOf(raw.url ?? info.url) ?? "";
      const observedAt = new Date(now()).toISOString();
      return {
        tab: args.tab,
        origin,
        generation: built.generation,
        snapshot: wrapUntrusted(built.text, {
          origin,
          tab: args.tab,
          source: "website text",
          observedAt,
          truncated: built.stats.truncated,
        }),
        stats: built.stats,
      };
    },

    async browser_screenshot(ctx, args) {
      const info = await resolveTab(ctx, args.tab);
      requireApprovedPage(ctx, args.tab, info);
      const entry = args.ref ? entryFor(args.tab, args.ref) : null;
      const shot = await driver.screenshot(args.tab, {
        backendNodeId: entry?.backendNodeId,
        fullPage: args.fullPage === true,
        // Credential and card fields must never appear in an image.
        maskCredentialFields: true,
        signal: ctx.signal,
      });
      ctx.check();
      const bytes = Math.floor((String(shot.data ?? "").length * 3) / 4);
      if (!shot.data || bytes > maxScreenshotBytes)
        throw new BrokerError("too_large");
      return {
        tab: args.tab,
        mimeType: shot.mimeType ?? "image/png",
        data: shot.data,
        bytes,
      };
    },

    async browser_read(ctx, args) {
      const info = await resolveTab(ctx, args.tab);
      requireApprovedPage(ctx, args.tab, info);
      const entry = args.ref ? entryFor(args.tab, args.ref) : null;
      const maxChars = args.maxChars ?? 8_000;
      const raw = await driver.readText(args.tab, {
        backendNodeId: entry?.backendNodeId,
        maxChars: maxChars * 2,
        signal: ctx.signal,
      });
      ctx.check();
      await pageFinal(ctx, args.tab);
      const clean = sanitizeBlock(raw?.text ?? "", maxChars);
      const origin = originOf(info.url) ?? "";
      const observedAt = new Date(now()).toISOString();
      return {
        tab: args.tab,
        origin,
        text: wrapUntrusted(clean.text, {
          origin,
          tab: args.tab,
          source: "website text",
          observedAt,
          truncated: clean.truncated,
        }),
        truncated: clean.truncated,
      };
    },

    async browser_click(ctx, args) {
      const { entry } = await guardedElementAction(ctx, args, "click");
      const result = await driver.click(args.tab, entry.backendNodeId, {
        signal: ctx.signal,
        check: ctx.check,
        agentId: ctx.grant.agentId,
      });
      blocked(result);
      ctx.check();
      await pageFinal(ctx, args.tab);
      return { tab: args.tab, clicked: args.ref };
    },

    async browser_type(ctx, args) {
      const { entry } = await guardedElementAction(ctx, args, "type", {
        text: args.text,
        submit: args.submit === true,
      });
      const result = await driver.type(
        args.tab,
        entry.backendNodeId,
        args.text,
        {
          submit: args.submit === true,
          signal: ctx.signal,
          check: ctx.check,
          agentId: ctx.grant.agentId,
        },
      );
      blocked(result);
      ctx.check();
      await pageFinal(ctx, args.tab);
      return {
        tab: args.tab,
        typed: args.text.length,
        submitted: args.submit === true,
      };
    },

    async browser_select(ctx, args) {
      const { entry } = await guardedElementAction(ctx, args, "select");
      await driver.select(args.tab, entry.backendNodeId, args.values, {
        signal: ctx.signal,
        check: ctx.check,
      });
      ctx.check();
      return { tab: args.tab, selected: args.values.length };
    },

    async browser_scroll(ctx, args) {
      const info = await resolveTab(ctx, args.tab);
      requireApprovedPage(ctx, args.tab, info);
      const entry = args.ref ? entryFor(args.tab, args.ref) : null;
      ctx.check();
      await driver.scroll(args.tab, {
        backendNodeId: entry?.backendNodeId,
        direction: args.direction,
        amount: args.amount ?? 600,
        signal: ctx.signal,
        check: ctx.check,
        agentId: ctx.grant.agentId,
      });
      ctx.check();
      return { tab: args.tab, scrolled: args.direction };
    },

    async browser_wait(ctx, args) {
      const info = await resolveTab(ctx, args.tab);
      requireApprovedPage(ctx, args.tab, info);
      const timeoutMs = Math.min(
        args.timeoutMs ?? DEFAULT_WAIT_MS,
        MAX_WAIT_MS,
      );
      const condition = {};
      if (args.text !== undefined) condition.text = args.text;
      if (args.textGone !== undefined) condition.textGone = args.textGone;
      if (args.url !== undefined) condition.url = args.url;
      if (args.idleMs !== undefined) condition.idleMs = args.idleMs;
      if (args.ref !== undefined)
        condition.backendNodeId = entryFor(args.tab, args.ref).backendNodeId;
      const outcome = await driver.wait(args.tab, condition, {
        timeoutMs,
        signal: ctx.signal,
        check: ctx.check,
      });
      ctx.check();
      await pageFinal(ctx, args.tab);
      return {
        tab: args.tab,
        matched: outcome?.matched === true,
        timedOut: outcome?.matched !== true,
      };
    },

    async browser_download(ctx, args) {
      const { described, generation } = await guardedElementAction(
        ctx,
        args,
        "download",
      );
      const check = () => {
        ctx.check();
        if (registryFor(args.tab).generation !== generation)
          throw new BrokerError("fenced");
      };
      const result = await driver.download(args.tab, described.element.href, {
        grantId: ctx.grant.id,
        signal: ctx.signal,
        check,
        authorize: async (url) => {
          await approvedNavigationTarget(ctx, args.tab, url);
          check();
        },
      });
      check();
      return {
        tab: args.tab,
        downloadId: result.downloadId,
        name: sanitizeUntrusted(result.name, 255),
        bytes: result.bytes,
        cleanupRequired: result.cleanupRequired === true,
      };
    },

    async browser_upload(ctx, args) {
      const upload = uploads.get(args.uploadId);
      if (!upload || upload.grantId !== ctx.grant.id || upload.used)
        throw new BrokerError(
          "invalid_input",
          "Unknown or already used upload.",
        );
      // Uploads always need the person's confirmation: the classifier says so.
      const { entry } = await guardedElementAction(ctx, args, "upload");
      upload.used = true;
      await driver.upload(args.tab, entry.backendNodeId, upload.path, {
        signal: ctx.signal,
        check: ctx.check,
      });
      // Chromium can read this File later, when the form is submitted.
      // Keep its one-use record until grant end; main owns staged cleanup.
      ctx.check();
      return {
        tab: args.tab,
        uploaded: sanitizeUntrusted(upload.name ?? "file", 80),
        bytes: upload.size,
      };
    },
  };

  // ---- dispatch ------------------------------------------------------------

  function enqueue(grantId, task) {
    const queue = queues.get(grantId) ?? { tail: Promise.resolve(), depth: 0 };
    if (queue.depth >= maxQueue) return Promise.resolve(fail("busy"));
    queue.depth += 1;
    const run = queue.tail.then(task, task).finally(() => {
      queue.depth -= 1;
    });
    queue.tail = run.catch(() => undefined);
    queues.set(grantId, queue);
    return run;
  }

  async function execute(token, grant, name, args, started) {
    const ctx = makeContext(token, grant);
    if (!ctx.fence) return fail("no_grant");
    const limit = setTimeout(() => {
      ctx.timedOut = true;
      ctx.controller.abort();
    }, maxActionMs);
    limit.unref?.();
    // A driver that ignores the abort signal must not be able to hang a call
    // past a revoke, take over or timeout: the race settles on abort.
    const aborted = new Promise((_, reject) => {
      ctx.signal.addEventListener(
        "abort",
        () => reject(new BrokerError("fenced")),
        {
          once: true,
        },
      );
    });
    aborted.catch(() => undefined);
    try {
      ctx.check();
      const data = await Promise.race([TOOL_IMPL[name](ctx, args), aborted]);
      ctx.check();
      const sendRuleOrigin = ctx.sendWithoutAskingOrigin;
      record(
        grant,
        name,
        args,
        sendRuleOrigin ? "sent_without_asking" : "ok",
        started,
        {
          summary: sendRuleOrigin
            ? `sent without asking (site rule ${sendRuleOrigin})`
            : `${name} ok`,
          origin: typeof data?.origin === "string" ? data.origin : undefined,
        },
      );
      return { ok: true, ...data };
    } catch (error) {
      const sendRuleNote = ctx.sendWithoutAskingOrigin
        ? `sent without asking (site rule ${ctx.sendWithoutAskingOrigin}); `
        : "";
      if (ctx.signal.aborted) {
        const verdict = ctx.fence?.check();
        const code = ctx.timedOut
          ? "timeout"
          : verdict && !verdict.ok
            ? verdict.code
            : "fenced";
        record(grant, name, args, "fenced", started, {
          code,
          summary: `${sendRuleNote}${name}: ${code}`,
        });
        return fail(code);
      }
      if (error instanceof BrokerError) {
        const status = FENCE_CODES.has(error.code)
          ? "fenced"
          : error.code === "confirmation_denied"
            ? "rejected"
            : DENIED_CODES.has(error.code)
              ? "denied"
              : "error";
        record(grant, name, args, status, started, {
          code: error.code,
          summary: `${sendRuleNote}${name}: ${error.code}`,
        });
        return fail(error.code, error.message, error.extra);
      }
      if (isDriverError(error)) {
        record(grant, name, args, "error", started, {
          code: error.driverCode,
          summary: `${sendRuleNote}${name}: ${error.driverCode}`,
        });
        return fail(error.driverCode, DRIVER_ERROR_CODES[error.driverCode]);
      }
      record(grant, name, args, "error", started, {
        code: "driver_error",
        summary: `${sendRuleNote}${name}: driver_error`,
      });
      return fail("driver_error");
    } finally {
      clearTimeout(limit);
      ctx.release();
    }
  }

  async function call(token, name, rawArgs) {
    const started = now();
    const auth = capabilities.authenticate(token);
    if (!auth.ok) return fail(auth.code);
    const grant = auth.grant;
    if (!isToolName(name)) {
      record(grant, String(name).slice(0, 40), {}, "error", started, {
        code: "invalid_input",
        summary: "unknown tool",
      });
      return fail("invalid_input", "Unknown tool.");
    }
    const valid = validateToolInput(name, rawArgs);
    if (!valid.ok) {
      record(grant, name, {}, "error", started, {
        code: "invalid_input",
        summary: `${name}: invalid input`,
      });
      return fail("invalid_input", valid.message);
    }
    return enqueue(grant.id, () =>
      execute(token, grant, name, valid.value, started),
    );
  }

  // ---- host (person facing) API ---------------------------------------------

  return {
    /** Tools exist only while a grant is active. */
    toolsFor(token) {
      return capabilities.authenticate(token).ok ? toolDescriptors() : [];
    },
    call,
    onEvent(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    confirm: (actionId) => settle(actionId, "approved"),
    reject: (actionId) => settle(actionId, "rejected"),
    pendingConfirmations() {
      return [...pending].map(([actionId, entry]) => ({
        actionId,
        grantId: entry.grantId,
        tabId: entry.tabId,
        summary: entry.summary,
        category: entry.category,
        ...(entry.sendRuleOrigin
          ? { sendRuleOrigin: entry.sendRuleOrigin }
          : {}),
        ...(entry.paymentLinkStep
          ? { paymentLinkStep: entry.paymentLinkStep }
          : {}),
        expiresAt: entry.expiresAt,
      }));
    },
    approveOrigin: (grantId, url, options) =>
      capabilities.approveOrigin(grantId, url, options),
    revoke: (grantId, reason) => capabilities.revoke(grantId, reason),
    takeOver: (grantId) => capabilities.takeOver(grantId),
    /** The person takes one tab back. The task keeps its other tabs. */
    releaseTab(grantId, tabId, reason = "person took over") {
      const grant = capabilities.getGrant(grantId);
      return grant ? handBack(grant, tabId, reason) : false;
    },
    /**
     * The person pressed a key or the mouse in a tab (never the agent's own
     * input). A task under default access loses that one tab until it asks
     * again; a task the person made keeps it, as it always did.
     */
    notifyHumanInput(tabId) {
      const grant = capabilities.grantForTab(tabId);
      if (grant?.defaultAccess) handBack(grant, tabId, "person is using it");
    },
    /** The person marked a tab private: no task may hold or see it. */
    notifyTabPrivate(tabId) {
      const grant = capabilities.grantForTab(tabId);
      if (!grant) return;
      if (grant.defaultAccess) handBack(grant, tabId, "made private");
      else capabilities.revoke(grant.id, "made private");
    },
    /** Native cleanup is separate from immediate, authoritative access fencing. */
    completeControlRelease: (grantId) =>
      Promise.all(
        [...controlReleases.values()]
          .filter((entry) => entry.grant?.id === grantId)
          .map(awaitControlRelease),
      ),
    /** Person retries retained cleanup; an in-flight attempt is never duplicated. */
    recoverControl,
    controlRecoveryRequired: (tabId) => controlReleases.has(tabId),
    /** Main retains network cleanup records and reports their recovery affordance. */
    notifyContainmentRecovery(tabId, required) {
      if (required)
        record(null, "browser_network", { tab: tabId }, "error", now(), {
          code: "network_recovery_required",
          summary: "Browser access revoked; network recovery required.",
        });
      emit("control-recovery", { tabId, required });
    },
    /** File ownership records stay in main while cleanup waits for recovery. */
    notifyUploadRecovery(tabIds, required) {
      for (const tabId of tabIds) {
        if (required)
          record(null, "browser_upload", { tab: tabId }, "error", now(), {
            code: "upload_recovery_required",
            summary: "Browser access revoked; file cleanup recovery required.",
          });
        emit("control-recovery", { tabId, required });
      }
    },
    /** Main reports retained download cleanup without giving the agent file access. */
    notifyDownloadRecovery(tabIds, required) {
      for (const tabId of tabIds) {
        if (required)
          record(null, "browser_download", { tab: tabId }, "error", now(), {
            code: "download_recovery_required",
            summary: "Browser access revoked; file cleanup recovery required.",
          });
        emit("control-recovery", { tabId, required });
      }
    },
    /** Host registers a file the person chose. The agent only gets the id. */
    registerUpload(grantId, { path, name, size }) {
      const grant = capabilities.getGrant(grantId);
      if (grant?.state !== "active") throw new BrokerError("no_grant");
      const uploadId = `u-${randomUUID()}`;
      uploads.set(uploadId, { grantId, path, name, size, used: false });
      return uploadId;
    },
    getLog: (options) => log.entries(options),
    sweep: () => capabilities.sweep(),
    /** The agent needs a browser and has none yet: the app should open one. */
    notifyAccessRequested({
      accessRequestId,
      agentId,
      taskId,
      communityOrigin,
      resume,
    }) {
      emit("access-requested", {
        accessRequestId,
        agentId,
        taskId,
        communityOrigin,
        resume: resume === true,
      });
    },
    notifyDocumentChanged(tabId) {
      registries.get(tabId)?.reset();
      documentIds.delete(tabId);
      for (const [actionId, entry] of pending) {
        if (entry.tabId === tabId) settle(actionId, "fenced");
      }
    },
    notifyTabClosed(tabId) {
      registries.delete(tabId);
      documentIds.delete(tabId);
      const grant = capabilities.grantForTab(tabId);
      if (grant?.primaryTabId === tabId)
        capabilities.revoke(grant.id, "tab closed");
      else if (grant) capabilities.unbindTab(grant.id, tabId);
      // Closing destroys the native view. Late cleanup results cannot revive it.
      controlReleases.delete(tabId);
    },
    /**
     * Synchronous navigation gate for the driver's will-navigate and
     * will-redirect handlers (they cannot await). Only tabs under an active
     * grant that is agent controlled are restricted.
     */
    checkNavigationSync(tabId, url) {
      const grant = capabilities.grantForTab(tabId);
      if (!grant || driver.controlOwnerOf?.(tabId) === "human")
        return { allow: true };
      const checked = checkUrl(url, {
        privateExceptions: grant.privateExceptions,
      });
      if (!checked.ok) return { allow: false, code: checked.code };
      if (!grant.allowedOrigins.includes(checked.origin)) {
        if (
          grant.defaultAccess &&
          isSameSite(checked.origin, grant.allowedOrigins)
        ) {
          try {
            capabilities.approveOrigin(grant.id, url);
            return { allow: true };
          } catch {
            // Fall through: the person is asked.
          }
        }
        noticeOrigin(grant, tabId, checked.origin, url);
        return {
          allow: false,
          code: "origin_approval_required",
          origin: checked.origin,
        };
      }
      return { allow: true };
    },
  };
}
