"use strict";

// Sandboxed preload: the only bridge between the renderer and the Electron
// main process. It forwards generic native requests and pushes; the renderer
// shim (src/shared/api/electronTauriShim.ts) turns them into Tauri's IPC
// contract. No Node or Electron object crosses this boundary.
const { contextBridge, ipcRenderer } = require("electron");

const LABEL_ARG = "--colony-window-label=";
// The browser tab kill switch (COLONY_DISABLE_BROWSER_TAB=1 in the main
// process) arrives as an argument, so a disabled app exposes no browser bridge.
const browserTabEnabled = !process.argv.includes("--colony-browser-tab=0");
const windowLabel =
  process.argv
    .find((arg) => arg.startsWith(LABEL_ARG))
    ?.slice(LABEL_ARG.length) ?? "main";
const listeners = new Map();
const browserListeners = new Set();
const browserBrokerListeners = new Set();
const browserSendRulesListeners = new Set();
const updaterListeners = new Set();
const ssLinkListeners = new Set();
let sequence = 0;

ipcRenderer.on("colony:event", (_event, message) => {
  for (const callback of listeners.values()) {
    try {
      callback(message);
    } catch {
      // A throwing renderer listener must not starve the others.
    }
  }
});

// A sign-in link has arrived in the main process. The message carries nothing: the renderer asks for the link.
ipcRenderer.on("colony:ss-link", () => {
  for (const callback of ssLinkListeners) {
    try {
      callback();
    } catch {
      /* Isolate renderer observers. */
    }
  }
});

ipcRenderer.on("colony:browser-event", (_event, message) => {
  for (const callback of browserListeners) {
    try {
      callback(message);
    } catch {
      // A throwing browser listener must not starve the others.
    }
  }
});

ipcRenderer.on("colony:updater-status", (_event, status) => {
  for (const callback of updaterListeners) {
    try {
      callback(status);
    } catch {
      // A throwing renderer listener must not starve the others.
    }
  }
});

ipcRenderer.on("colony:browser-broker-event", (_event, message) => {
  for (const callback of browserBrokerListeners) {
    try {
      callback(message);
    } catch {
      /* Isolate renderer observers. */
    }
  }
});

ipcRenderer.on("colony:browser-send-rules-changed", (_event, message) => {
  for (const callback of browserSendRulesListeners) {
    try {
      callback(message);
    } catch {
      /* Isolate renderer observers. */
    }
  }
});

// Signal Story sign-in (main window only): the one-time link from the mail, and where the relay is.
if (windowLabel === "main")
  contextBridge.exposeInMainWorld("colonySignalStory", {
    takeLink: () => ipcRenderer.invoke("colony:ss", "take-link"),
    config: () => ipcRenderer.invoke("colony:ss", "config"),
    onLink: (callback) => {
      if (typeof callback !== "function")
        throw new Error("Invalid sign-in listener");
      ssLinkListeners.add(callback);
      return () => ssLinkListeners.delete(callback);
    },
  });

contextBridge.exposeInMainWorld("colonyBrowserBroker", {
  request: (action, payload = {}) =>
    ipcRenderer.invoke("colony:browser-broker", action, payload),
  onEvent: (callback) => {
    if (typeof callback !== "function")
      throw new Error("Invalid browser task listener");
    browserBrokerListeners.add(callback);
    return () => browserBrokerListeners.delete(callback);
  },
});

if (windowLabel === "main")
  contextBridge.exposeInMainWorld("colonyBrowserSendRules", {
    list: (businessId) =>
      ipcRenderer.invoke("colony:browser-send-rules", "list", { businessId }),
    remove: (businessId, origin) =>
      ipcRenderer.invoke("colony:browser-send-rules", "remove", {
        businessId,
        origin,
      }),
    confirmSend: (actionId, businessId, origin) =>
      ipcRenderer.invoke("colony:browser-send-rules", "confirm-send", {
        actionId,
        businessId,
        origin,
      }),
    onChange: (callback) => {
      if (typeof callback !== "function")
        throw new Error("Invalid browser send-rule listener");
      browserSendRulesListeners.add(callback);
      return () => browserSendRulesListeners.delete(callback);
    },
  });

async function browserRequest(action, payload = {}) {
  const reply = await ipcRenderer.invoke("colony:browser", action, payload);
  if (!reply.ok)
    throw new Error(String(reply.error || "Browser operation failed"));
  return reply.result;
}

contextBridge.exposeInMainWorld("colonyDesktop", {
  platform: process.platform,
  windowLabel,
  request: async (type, payload) => {
    const reply = await ipcRenderer.invoke("colony:request", type, payload);
    if (!reply.ok) throw reply.error;
    return reply.result;
  },
  subscribe: (callback) => {
    if (typeof callback !== "function") throw new Error("Invalid listener");
    const id = ++sequence;
    listeners.set(id, callback);
    return () => listeners.delete(id);
  },
  updater: {
    getStatus: () => ipcRenderer.invoke("colony:updater", "status"),
    check: () => ipcRenderer.invoke("colony:updater", "check"),
    install: () => ipcRenderer.invoke("colony:updater", "install"),
    subscribe: (callback) => {
      if (typeof callback !== "function")
        throw new Error("Invalid updater listener");
      updaterListeners.add(callback);
      return () => updaterListeners.delete(callback);
    },
  },
});

if (browserTabEnabled)
  contextBridge.exposeInMainWorld("colonyBrowserHost", {
    createTab: (options) => browserRequest("create", options),
    listTabs: () => browserRequest("list"),
    attach: (tabId, bounds, visible) =>
      browserRequest("attach", { tabId, bounds, visible }),
    detach: (tabId) => browserRequest("detach", { tabId }),
    navigate: (tabId, url) => browserRequest("navigate", { tabId, url }),
    back: (tabId) => browserRequest("back", { tabId }),
    forward: (tabId) => browserRequest("forward", { tabId }),
    reload: (tabId) => browserRequest("reload", { tabId }),
    stop: (tabId) => browserRequest("stop", { tabId }),
    setControlOwner: (tabId, controlOwner) =>
      browserRequest("control-owner", { tabId, controlOwner }),
    setAgentCursorLabels: (tabId, labels) =>
      browserRequest("cursor-labels", { tabId, labels }),
    setPrivate: (tabId, value) =>
      browserRequest("set-private", { tabId, private: value }),
    focus: (tabId) => browserRequest("focus", { tabId }),
    revealDownload: (downloadId) =>
      browserRequest("reveal-download", { downloadId }),
    closeTab: (tabId) => browserRequest("close", { tabId }),
    closeBusiness: (businessId) =>
      browserRequest("close-business", { businessId }),
    closeClient: (businessId, clientId) =>
      browserRequest("close-client", { businessId, clientId }),
    forgetBusiness: (businessId) =>
      browserRequest("forget-business", { businessId }),
    forgetClient: (businessId, clientId) =>
      browserRequest("forget-client", { businessId, clientId }),
    forgetAll: () => browserRequest("forget-all", {}),
    onEvent: (callback) => {
      if (typeof callback !== "function")
        throw new Error("Invalid browser listener");
      browserListeners.add(callback);
      return () => browserListeners.delete(callback);
    },
  });
