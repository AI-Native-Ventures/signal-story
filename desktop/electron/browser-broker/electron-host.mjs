import { fileURLToPath } from "node:url";
import { createBrowserAgentHost } from "./browser-agent-host.mjs";
import { createPageDriver } from "./page-driver.mjs";
import { readPackagedGate } from "./packaged-gate.mjs";
import { createEgressProxy } from "./egress-proxy.mjs";
import { createUploadStagingStore } from "./upload-staging.mjs";
import { createBrowserDownloadManager } from "./download-manager.mjs";

export const BROWSER_BROKER_EVENT_CHANNEL = "colony:browser-broker-event";
export const MAX_UPLOAD_BYTES = 32 * 1024 * 1024;

/** Compose the main-owned broker. The renderer receives neither driver nor secret. */
export async function createElectronBrowserAgentHost({
  browserHost,
  enabled = false,
  execPath = process.execPath,
  scriptPath = fileURLToPath(new URL("./mcp-server.mjs", import.meta.url)),
  chooseFile = async () => null,
  socketPath,
  gateEnvironment = process.env,
  uploadStagingRoot,
  uploadStagingOptions = {},
  downloadOptions = {},
  // Source fixtures may inject this; packaged main uses the dual-opt-in gate.
  fixturePrivateExceptions = [],
  proxyFactory = createEgressProxy,
  hostOptions = {},
  rememberSendOrigin,
} = {}) {
  if (!enabled) return createBrowserAgentHost({ enabled: false });
  const packagedGate = await readPackagedGate(gateEnvironment);
  const staging = createUploadStagingStore({
    ...uploadStagingOptions,
    rootPath: uploadStagingRoot,
  });
  let uploadFailure = false;
  let downloadFailure = false;
  const adapter = browserHost.agentAdapter;
  const profiles = new Map();
  let tail = Promise.resolve();
  let stopped = false;
  const serialize = (task) => {
    const result = tail.then(task);
    tail = result.catch(() => undefined);
    return result;
  };
  const downloads = createBrowserDownloadManager({
    ...downloadOptions,
    staging,
    downloadsPath: adapter.downloadDirectory(),
    fetchForTab: (tabId, url, options) => {
      const session = adapter.session(tabId);
      if (!session?.fetch)
        throw new Error("Browser download session unavailable");
      return session.fetch(url, options);
    },
    remember: (...args) => adapter.rememberDownload(...args),
    onRecovery: () => {
      downloadFailure = true;
      host.broker.notifyDownloadRecovery(adapter.tabIds(), true);
    },
  });
  const driver = createPageDriver({ adapter, downloads });
  const host = await createBrowserAgentHost({
    // The packaged gate keeps grants person-made: it proves that path exactly.
    defaultAccess: !packagedGate,
    ...hostOptions,
    enabled: true,
    driver,
    execPath,
    scriptPath,
    socketPath,
    chooseFile: async (grantId) => {
      const check = () => {
        if (stopped || host.capabilities.getGrant(grantId)?.state !== "active")
          throw new Error("No active grant for this upload");
      };
      check();
      if (uploadFailure) throw new Error("Browser upload recovery is required");
      const filePath = await chooseFile();
      if (!filePath) return null;
      check();
      try {
        const file = await staging.stage(grantId, filePath, { check });
        return {
          ...file,
          cleanup: async () => {
            try {
              await staging.cleanup(file.id);
            } catch {
              uploadFailure = true;
              throw new Error("Browser upload recovery is required");
            }
          },
        };
      } catch {
        uploadFailure ||= staging
          .pending()
          .some((entry) => entry.cleanupRequired);
        throw new Error("Browser upload could not be staged");
      }
    },
  });

  async function recoverUploads() {
    try {
      await downloads.recover();
      if (downloadFailure) {
        downloadFailure = false;
        host.broker.notifyDownloadRecovery(adapter.tabIds(), false);
      }
      await staging.recover();
      for (const entry of staging.pending()) {
        if (host.capabilities.getGrant(entry.grantId)?.state !== "active")
          await staging.cleanup(entry.id);
      }
      const recovered = uploadFailure;
      uploadFailure = false;
      if (recovered) host.broker.notifyUploadRecovery(adapter.tabIds(), false);
    } catch {
      // The staging store retains ownership records before any payload write.
      uploadFailure = true;
      throw new Error("Browser upload recovery is required");
    }
  }

  function ownedTab(payload, senderId) {
    const tab = adapter.getTab(payload.tabId);
    if (!tab || !adapter.ownedBy(tab.id, senderId))
      throw new Error("Browser tab is unavailable to this app window");
    return tab;
  }

  function ownedGrant(grantId, senderId) {
    const grant = host.capabilities.getGrant(grantId);
    if (!grant || !adapter.ownedBy(grant.primaryTabId, senderId))
      throw new Error("Browser task is unavailable to this app window");
    return grant;
  }

  async function prepare(tab, privateExceptions) {
    const session = adapter.session(tab.id);
    let profile = profiles.get(session);
    if (profile?.failure && !profileActive(session)) {
      await cleanup(profile);
      profile = null;
    }
    if (profile) return profile;
    const proxy = proxyFactory({
      getPrivateExceptions: () => privateExceptions,
    });
    const port = await proxy.start();
    profile = { proxy, session, tabId: tab.id, failure: null };
    profiles.set(session, profile);
    // Closing existing connections and cache prevents reuse of pre-grant traffic.
    try {
      await session.setProxy({
        mode: "fixed_servers",
        proxyRules: `http=127.0.0.1:${port};https=127.0.0.1:${port}`,
        proxyBypassRules: "<-loopback>",
      });
      await session.closeAllConnections();
      await session.clearCache();
      return profile;
    } catch (error) {
      profile.failure = error;
      throw new Error("Browser network containment could not be installed");
    }
  }

  function profileActive(session) {
    // Check all live tabs sharing the same business profile, including extras.
    return adapter
      .tabIds()
      .some(
        (id) =>
          adapter.session(id) === session &&
          (host.capabilities.grantForTab(id) ||
            host.broker.controlRecoveryRequired(id)),
      );
  }

  async function cleanup(profile) {
    // Keep the restrictive proxy attached until old sockets have been drained.
    await profile.session.closeAllConnections();
    await profile.session.setProxy({ mode: "direct" });
    await profile.proxy.stop();
    profiles.delete(profile.session);
    for (const id of adapter.tabIds()) {
      if (adapter.session(id) === profile.session)
        host.broker.notifyContainmentRecovery(id, false);
    }
  }

  const unsubscribe = host.onEvent((event) => {
    if (
      !(
        event.type === "grant-changed" &&
        ["revoked", "expired", "taken-over"].includes(event.state)
      ) &&
      !(event.type === "control-recovery" && event.required === false)
    )
      return;
    void serialize(async () => {
      try {
        await recoverUploads();
      } catch {
        host.broker.notifyUploadRecovery(adapter.tabIds(), true);
      }
      for (const profile of profiles.values()) {
        if (profileActive(profile.session)) continue;
        try {
          await cleanup(profile);
        } catch (error) {
          // Retain the cleanup record and restrictive proxy for the next retry.
          profile.failure = error;
          for (const id of adapter.tabIds()) {
            if (adapter.session(id) === profile.session)
              host.broker.notifyContainmentRecovery(id, true);
          }
        }
      }
    });
  });
  adapter.setHumanActionHandler((tabId) => {
    const grant = host.capabilities.grantForTab(tabId);
    if (!grant) return;
    // Under default access the person using one tab takes back only that tab.
    if (grant.defaultAccess)
      host.broker.releaseTab(grant.id, tabId, "person is using it");
    else host.broker.takeOver(grant.id);
  });

  async function handleRequest(action, payload, senderId) {
    if (stopped) throw new Error("The agent browser is stopped");
    if (!payload || typeof payload !== "object" || Array.isArray(payload))
      throw new Error("Invalid agent browser request");
    if (action === "agent-status") {
      if (!payload.tabId)
        return { enabled: true, defaultAccess: host.defaultAccess === true };
      const tab = ownedTab(payload, senderId);
      return {
        enabled: true,
        defaultAccess: host.defaultAccess === true,
        recoveryRequired:
          host.broker.controlRecoveryRequired(tab.id) ||
          uploadFailure ||
          downloadFailure ||
          Boolean(profiles.get(adapter.session(tab.id))?.failure),
      };
    }
    if (action === "agent-recover-control") {
      const tab = ownedTab(payload, senderId);
      await host.broker.recoverControl(tab.id);
      await serialize(async () => {
        await recoverUploads();
        const profile = profiles.get(adapter.session(tab.id));
        if (!profile?.failure) return;
        if (profileActive(profile.session))
          throw new Error(
            "Stop the other browser tasks before recovering this profile",
          );
        await cleanup(profile);
      });
      return { recovered: true };
    }
    if (action === "agent-grant")
      return serialize(async () => {
        const tab = ownedTab(payload, senderId);
        await recoverUploads();
        if (
          tab.businessId !== payload.businessId ||
          tab.clientId !== (payload.clientId ?? null)
        )
          throw new Error("Browser task does not match the tab profile");
        if (host.capabilities.grantForTab(tab.id))
          throw new Error("This tab already has an active browser task");
        if (payload.privateExceptions?.length)
          throw new Error("Private network browsing is not enabled");
        if (payload.defaultAccess === true && !host.defaultAccess)
          throw new Error("Default browser access is not enabled");
        const privateExceptions = packagedGate
          ? packagedGate.exceptionsFor(payload)
          : fixturePrivateExceptions;
        const profile = await prepare(tab, privateExceptions);
        if (profile.failure)
          throw new Error("Browser network containment requires recovery");
        // The tab may have closed or changed scope while setProxy was pending.
        try {
          ownedTab(payload, senderId);
          const grant = await host.handleRequest(action, {
            ...payload,
            privateExceptions,
          });
          packagedGate?.consume();
          return grant;
        } catch (error) {
          if (!profileActive(profile.session)) await cleanup(profile);
          throw error;
        }
      });
    if (["agent-confirm", "agent-reject"].includes(action)) {
      const pending = host.broker
        .pendingConfirmations()
        .find((entry) => entry.actionId === payload.actionId);
      if (!pending) return { resolved: false };
      ownedGrant(pending.grantId, senderId);
    } else if (
      ![
        "agent-pending",
        "agent-log",
        "agent-grants",
        "agent-access-requests",
      ].includes(action)
    ) {
      ownedGrant(payload.grantId, senderId);
      if (packagedGate && action === "agent-approve-origin")
        throw new Error("Packaged gate fixture origin cannot be widened");
      if (payload.allowPrivate)
        throw new Error("Private network browsing is not enabled");
    }
    if (action === "agent-grants")
      return adapter
        .tabIds()
        .filter((id) => adapter.ownedBy(id, senderId))
        .map((id) => host.capabilities.grantForTab(id))
        .filter(
          (grant, index, all) =>
            grant && all.findIndex((other) => other?.id === grant.id) === index,
        );
    if (action === "agent-pending")
      return host.broker
        .pendingConfirmations()
        .filter((entry) => adapter.ownedBy(entry.tabId, senderId));
    if (action === "agent-access-requests")
      return host.handleRequest(action, payload);
    if (action === "agent-log") {
      if (payload.grantId) ownedGrant(payload.grantId, senderId);
      return (await host.handleRequest(action, payload)).filter((entry) =>
        adapter.ownedBy(entry.tabId, senderId),
      );
    }
    const result = await host.handleRequest(action, payload);
    if (
      ["agent-revoke", "agent-take-over", "agent-release-tab"].includes(action)
    )
      await tail;
    return result;
  }

  async function confirmWithSendRule({
    actionId,
    businessId,
    origin,
    senderId,
  }) {
    if (stopped) throw new Error("The agent browser is stopped");
    if (typeof rememberSendOrigin !== "function")
      throw new Error("Browser send rules are unavailable.");
    const pending = host.broker
      .pendingConfirmations()
      .find((entry) => entry.actionId === actionId);
    if (!pending) return { resolved: false };
    const grant = ownedGrant(pending.grantId, senderId);
    if (grant.businessId !== businessId || pending.sendRuleOrigin !== origin)
      throw new Error("The send confirmation does not match this site rule.");
    const origins = await rememberSendOrigin(grant.businessId, origin);
    return {
      resolved: host.broker.confirm(actionId),
      origins,
    };
  }

  return {
    ...host,
    /** True once the app began shutting the agent browser down. */
    get stopped() {
      return stopped;
    },
    // A cleared native or network fence cannot hide retained file cleanup.
    onEvent: (listener) =>
      host.onEvent((event) => {
        if (event.type === "control-recovery" && !event.required)
          listener({
            ...event,
            required:
              uploadFailure ||
              downloadFailure ||
              host.broker.controlRecoveryRequired(event.tabId) ||
              Boolean(profiles.get(adapter.session(event.tabId))?.failure),
          });
        else listener(event);
      }),
    handleRequest,
    confirmWithSendRule,
    async stop() {
      stopped = true;
      unsubscribe();
      await host.stop();
      await downloads.stop();
      await tail;
      await staging.cleanupAll();
      for (const profile of profiles.values()) await cleanup(profile);
    },
  };
}

/** Trust the registered app main frame, never a remote browser tab or subframe. */
export function createBrowserBrokerIpcHandler({ windows, trusted, getHost }) {
  return async (event, action, payload = {}) => {
    const entry = windows.get(event.sender.id);
    if (
      entry?.label !== "main" ||
      event.senderFrame !== entry.window.webContents.mainFrame ||
      !trusted(event.senderFrame.url)
    )
      throw new Error("Untrusted agent browser caller");
    const host = getHost();
    if (action === "agent-status" && (!host.enabled || !payload?.tabId))
      return {
        enabled: host.enabled,
        defaultAccess: host.defaultAccess === true,
      };
    if (host.stopped) {
      // The app is quitting while its window still refreshes the controls.
      // There is nothing to report, so say so instead of logging an error.
      if (action === "agent-status") return { enabled: false };
      if (
        [
          "agent-grants",
          "agent-pending",
          "agent-log",
          "agent-access-requests",
        ].includes(action)
      )
        return [];
    }
    return host.handleRequest(action, payload, event.sender.id);
  };
}
