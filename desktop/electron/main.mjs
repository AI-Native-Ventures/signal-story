import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import {
  BrowserWindow,
  Menu,
  WebContentsView,
  app,
  autoUpdater as nativeAutoUpdater,
  dialog,
  ipcMain,
  net,
  protocol,
  powerMonitor,
  screen,
  session,
  shell,
} from "electron";
import { installAppMenu } from "./app-menu.mjs";
import { APP_NAME, applyAppBranding, keepWindowTitle } from "./branding.mjs";
import { BROWSER_TAB_USER_AGENT, createBrowserHost } from "./browser-host.mjs";
import {
  createElectronBrowserAgentHost,
  createBrowserBrokerIpcHandler,
  BROWSER_BROKER_EVENT_CHANNEL,
} from "./browser-broker/electron-host.mjs";
import { createBrowserSendRuleStore } from "./browser-broker/send-rules.mjs";
import {
  BROWSER_SEND_RULES_CHANGED_CHANNEL,
  BROWSER_SEND_RULES_CHANNEL,
  createBrowserSendRulesIpcHandler,
} from "./browser-broker/send-rules-ipc.mjs";
import {
  applyWindowAction,
  createAppWindow,
  validWindowLabel,
} from "./app-window.mjs";
import {
  createDeepLinkRouter,
  deepLinkSchemesFromConfig,
  registerDeepLinkSchemes,
} from "./deep-links.mjs";
import { browserAgentEnabled } from "./browser-broker/feature-flag.mjs";
import { NativeHost } from "./native-host.mjs";
import { createBuzzMediaProtocolHandler } from "./protocols.mjs";
import { createQuitCoordinator } from "./quit-coordinator.mjs";
import { apiBaseFromEnv, createAuthLinkInbox } from "./ss-auth.mjs";
import { revealElectronWindow } from "./window-activation.mjs";
import {
  nativeProfileId,
  runtimePaths,
  userDataPath,
} from "./runtime-paths.mjs";
import { createChatGptRuntime } from "./chatgpt/runtime.mjs";
// Native child windows created by window.open use Chromium's fallback UA for
// their renderer. Set it before Electron becomes ready; app windows pin their
// original Electron UA in createAppWindow.
app.userAgentFallback = BROWSER_TAB_USER_AGENT;
const updaterRuntimeModule = await import(
  app.isPackaged
    ? "./electron-updater-runtime.cjs"
    : "./electron-updater-runtime.mjs"
);
const updaterRuntime = updaterRuntimeModule.default ?? updaterRuntimeModule;
const {
  autoUpdater,
  createElectronUpdaterService,
  createMacSelfUpdater,
  resolveUpdateMetadataUrl,
} = updaterRuntime;

const desktop = fileURLToPath(new URL("..", import.meta.url));
const smoke = process.env.COLONY_ELECTRON_SMOKE === "1";
if (browserAgentEnabled()) app.commandLine.appendSwitch("disable-quic");
const runtime = runtimePaths({
  packaged: app.isPackaged,
  appPath: desktop,
  resourcesPath: process.resourcesPath,
  env: process.env,
  platform: process.platform,
});
const devUrl = runtime.devUrl || null;
const SHOW_WINDOW_EVENT = "electron-shell:show-window";
const tauriConfig = JSON.parse(
  readFileSync(path.join(desktop, "src-tauri", "tauri.conf.json"), "utf8"),
);
const releaseCapabilities = (() => {
  try {
    const capabilities = JSON.parse(
      readFileSync(
        path.join(desktop, "electron", "release-capabilities.json"),
        "utf8",
      ),
    );
    if (
      capabilities.schemaVersion !== 1 ||
      typeof capabilities.release !== "boolean" ||
      typeof capabilities.autoUpdate !== "boolean" ||
      typeof capabilities.signed !== "boolean" ||
      typeof capabilities.platformKey !== "string"
    ) {
      return null;
    }
    return {
      ...capabilities,
      // Absent in packages made before in-app Mac updates: treated as off.
      selfUpdate: capabilities.selfUpdate === true,
      updateTestOverride: capabilities.updateTestOverride === true,
    };
  } catch {
    return null;
  }
})();
const deepLinkSchemes = deepLinkSchemesFromConfig(tauriConfig);

// The name people see (app menu, About panel, window titles, taskbar). It never
// feeds a data path: the userData folder below is fixed.
applyAppBranding(app);
app.setPath(
  "userData",
  userDataPath({
    appData: app.getPath("appData"),
    packaged: app.isPackaged,
    env: process.env,
  }),
);
const browserSendRules = createBrowserSendRuleStore(app.getPath("userData"));
// Kill switch for the visible browser tab. It is on by default; setting
// COLONY_DISABLE_BROWSER_TAB=1 removes the renderer bridge and refuses tabs.
const browserTabEnabled = process.env.COLONY_DISABLE_BROWSER_TAB !== "1";
const browserHost = createBrowserHost({
  WebContentsView,
  BrowserWindow,
  session,
  userDataPath: app.getPath("userData"),
  downloadsPath: app.getPath("downloads"),
  showItemInFolder: (target) => shell.showItemInFolder(target),
  enabled: browserTabEnabled,
});
const primaryInstance = smoke || app.requestSingleInstanceLock();
if (!primaryInstance) app.quit();

protocol.registerSchemesAsPrivileged([
  {
    scheme: "colony",
    privileges: {
      standard: true,
      secure: true,
      supportFetchAPI: true,
      stream: true,
    },
  },
  {
    scheme: "buzz-media",
    privileges: {
      standard: true,
      secure: true,
      supportFetchAPI: true,
      corsEnabled: true,
      stream: true,
    },
  },
]);

let host = null;
let mainWindow = null;
let updaterService = null;
let chatGpt = null;
let browserAgentHost = null;
let chatGptRuntime = null;
/** Open-window registry keyed by webContents id. */
const windows = new Map();

// One way out of the app for the person, the app itself and the updater: stop the native
// host, let every window close, then quit. See quit-coordinator.mjs for why the updater
// needs this.
const quitCoordinator = createQuitCoordinator({
  app,
  updateEvents: nativeAutoUpdater,
  platform: process.platform,
  hasHost: () => host !== null,
  teardown: async () => {
    updaterService?.stop();
    browserHost.disposeAll();
    await Promise.allSettled([...windows.values()].map((e) => e.dispose()));
    await shutdown();
    for (const entry of windows.values())
      if (!entry.window.isDestroyed()) entry.window.destroy();
  },
});
const quitApp = () => quitCoordinator.quit();

// Signal Story sign-in: the link in the mail (`signalstory://auth?t=`) is held here until the sign-in screen takes it,
// and `SS_API_BASE` (a fixture server or a local relay) is the one override of where the app talks to the relay.
const SS_CHANNEL = "colony:ss";
const SS_LINK_EVENT = "colony:ss-link";
const ssApiBase = apiBaseFromEnv(process.env);
const authLinks = createAuthLinkInbox({
  notify: () => {
    if (mainWindow && !mainWindow.isDestroyed())
      mainWindow.webContents.send(SS_LINK_EVENT);
  },
});

const deepLinks = createDeepLinkRouter({
  schemes: deepLinkSchemes,
  revealWindow,
  onAuthLink: (token) => authLinks.push(token),
});

app.on("open-url", (event, url) => deepLinks.handleOpenUrl(event, url));
app.on("second-instance", (_event, commandLine) =>
  deepLinks.handleSecondInstance(commandLine),
);

function revealWindow() {
  revealElectronWindow(mainWindow, {
    backgroundMode: process.env.COLONY_ELECTRON_BACKGROUND === "1",
  });
}

/** Content-Security-Policy from the Tauri config, adapted to the colony scheme. */
async function contentSecurityPolicy(html) {
  const config = JSON.parse(
    await readFile(path.join(desktop, "src-tauri", "tauri.conf.json"), "utf8"),
  );
  // Inline scripts in our own entry document are authorized by content hash.
  const hashes = [...html.matchAll(/<script([^>]*)>([\s\S]*?)<\/script>/g)]
    .filter((match) => !/\bsrc=/.test(match[1]) && match[2].trim())
    .map(
      (match) =>
        ` 'sha256-${createHash("sha256").update(match[2]).digest("base64")}'`,
    )
    .join("");
  let csp = config.app.security.csp.replace(
    "script-src 'self'",
    `script-src 'self'${hashes}`,
  );
  if (devUrl) {
    // Vite serves modules and HMR over the dev origin.
    const origin = new URL(devUrl).origin;
    const ws = origin.replace(/^http/, "ws");
    csp = csp
      .replace("script-src 'self'", `script-src 'self' ${origin}`)
      .replace("connect-src 'self'", `connect-src 'self' ${origin} ${ws}`);
  }
  return csp;
}

function serveRenderer(csp) {
  const root = runtime.rendererRoot;
  protocol.handle("colony", async (request) => {
    const url = new URL(request.url);
    if (url.hostname !== "app")
      return new Response("Not found", { status: 404 });
    const relative = decodeURIComponent(url.pathname).replace(/^\/+/, "");
    const file = path.resolve(
      root,
      !relative || !path.extname(relative) ? "index.html" : relative,
    );
    if (!file.startsWith(root + path.sep))
      return new Response("Not found", { status: 404 });
    const response = await net.fetch(pathToFileURL(file).href);
    const headers = new Headers(response.headers);
    headers.set("Content-Security-Policy", csp);
    return new Response(response.body, { status: response.status, headers });
  });
}

/** Host events through which native code drives the Electron windows. */
const SHELL_EVENTS = {
  showWindow: SHOW_WINDOW_EVENT,
  quit: "electron-shell:quit",
  windowAction: "electron-shell:window-action",
  vibrancy: "electron-shell:set-window-vibrancy",
  openHuddle: "electron-shell:open-huddle-window",
  closeHuddle: "electron-shell:close-huddle-window",
};

function windowByLabel(label) {
  for (const entry of windows.values()) if (entry.label === label) return entry;
  return null;
}

function openExternal(url) {
  // External links open in the system browser, never inside the app.
  try {
    const parsed = new URL(url);
    if (["https:", "http:", "mailto:"].includes(parsed.protocol))
      void shell.openExternal(parsed.href);
  } catch {
    // Ignore malformed targets.
  }
}

async function boot() {
  await app.whenReady();
  browserAgentHost = await createElectronBrowserAgentHost({
    browserHost,
    enabled: browserTabEnabled && browserAgentEnabled(),
    uploadStagingRoot: path.join(
      app.getPath("userData"),
      "browser-agent-uploads",
    ),
    execPath: process.execPath,
    scriptPath: fileURLToPath(
      new URL("./browser-broker/mcp-server.mjs", import.meta.url),
    ),
    rememberSendOrigin: (businessId, origin) =>
      browserSendRules.add(businessId, origin),
    hostOptions: {
      brokerOptions: {
        isSendWithoutAsking: (businessId, origin) =>
          browserSendRules.has(businessId, origin),
      },
    },
    chooseFile: async () => {
      const result = await dialog.showOpenDialog(mainWindow, {
        properties: ["openFile"],
      });
      return result.canceled ? null : result.filePaths[0];
    },
  });
  chatGptRuntime = createChatGptRuntime({
    userData: app.getPath("userData"),
    openExternal: (url) => shell.openExternal(url),
    bringToFront: revealWindow,
  });
  chatGpt = chatGptRuntime.service;
  await chatGptRuntime.start();
  powerMonitor.on("resume", () => {
    if (chatGpt.policy.enabled) void chatGpt.wake();
  });
  installAppMenu({ Menu, app });
  registerDeepLinkSchemes(app, deepLinkSchemes, {
    isDefaultApp: process.defaultApp,
    executablePath: process.execPath,
    appPath: path.resolve(process.argv[1] || app.getAppPath()),
  });
  deepLinks.handleInitialArgv(process.argv);
  const html = devUrl
    ? await (await fetch(devUrl)).text()
    : await readFile(path.join(runtime.rendererRoot, "index.html"), "utf8");
  const csp = await contentSecurityPolicy(html);
  serveRenderer(csp);

  const profileId = nativeProfileId(app.getPath("userData"));
  host = new NativeHost(runtime.nativeHost, {
    browserAgentHost,
    env: {
      ...process.env,
      COLONY_ELECTRON_PACKAGED: app.isPackaged ? "1" : "0",
      COLONY_ELECTRON_PROFILE_ID: profileId,
    },
    timeout: 120_000,
  });

  const appUrl = devUrl || "colony://app/";
  const origin = devUrl ? new URL(devUrl).origin : "colony://app";
  const trusted = (url) => {
    try {
      return devUrl
        ? new URL(url).origin === origin
        : url.startsWith("colony://app/");
    } catch {
      return false;
    }
  };
  const openWindow = (label, browserOptions) => {
    const entry = createAppWindow({
      label,
      host,
      desktop,
      trusted,
      onUntrustedOpen: openExternal,
      browserOptions,
      chatGpt,
      browserTabEnabled,
    });
    keepWindowTitle(entry.window);
    const id = entry.window.webContents.id;
    windows.set(id, entry);
    entry.window.on("closed", () => {
      browserHost.disposeWindow(entry.window);
      windows.delete(id);
    });
    return entry;
  };

  const main = openWindow("main", {
    width: 1280,
    height: 820,
    minWidth: 800,
    minHeight: 500,
    title: APP_NAME,
    titleBarStyle: process.platform === "darwin" ? "hiddenInset" : "default",
  });
  const window = main.window;
  mainWindow = window;
  browserAgentHost.onEvent((event) => {
    if (!window.isDestroyed())
      window.webContents.send(BROWSER_BROKER_EVENT_CHANNEL, event);
  });

  // A local update test build (never a release) may read its manifest from a
  // loopback server; see resolveUpdateMetadataUrl.
  const updateTestBuild =
    releaseCapabilities?.updateTestOverride === true &&
    releaseCapabilities.release === false;
  if (
    app.isPackaged &&
    !smoke &&
    (releaseCapabilities?.release || updateTestBuild)
  ) {
    const macSelfUpdater =
      process.platform === "darwin" && releaseCapabilities.selfUpdate
        ? createMacSelfUpdater({
            executablePath: app.getPath("exe"),
            userDataDir: app.getPath("userData"),
            currentVersion: app.getVersion(),
            requestQuit: () => quitApp(),
            allowInsecureLoopback: updateTestBuild,
            // A local test build relaunches with the same throwaway profile
            // and host; a release relaunches with a plain environment.
            relaunchEnv: updateTestBuild
              ? Object.fromEntries(
                  [
                    "HOME",
                    "COLONY_ELECTRON_USER_DATA",
                    "COLONY_NATIVE_HOST",
                    "COLONY_ELECTRON_BACKGROUND",
                    "COLONY_UPDATE_TEST_METADATA_URL",
                  ]
                    .filter((name) => typeof process.env[name] === "string")
                    .map((name) => [name, process.env[name]]),
                )
              : {},
          })
        : null;
    updaterService = createElectronUpdaterService({
      autoUpdater,
      currentVersion: app.getVersion(),
      currentBuild: releaseCapabilities,
      platformKey: releaseCapabilities.platformKey,
      metadataUrl: resolveUpdateMetadataUrl({
        capabilities: releaseCapabilities,
        env: process.env,
      }),
      macSelfUpdater,
      onStatus: (status) => {
        for (const entry of windows.values()) {
          if (
            !entry.window.isDestroyed() &&
            !entry.window.webContents.isDestroyed()
          ) {
            entry.window.webContents.send("colony:updater-status", status);
          }
        }
      },
    });
    void updaterService.start();
  }

  host.on("disconnected", (message) => {
    if (quitCoordinator.isQuitting()) return;
    // A clean host exit is a native quit request (tray or app menu Quit).
    if (host.child.exitCode === 0) {
      void quitApp();
      return;
    }
    console.error(`Colony native host stopped: ${message}`);
    for (const entry of windows.values())
      entry.send({ type: "shell", name: "disconnected", payload: message });
  });

  ipcMain.handle("colony:request", async (event, type, payload = {}) => {
    try {
      const entry = windows.get(event.sender.id);
      if (
        !entry ||
        event.senderFrame !== entry.window.webContents.mainFrame ||
        !trusted(event.senderFrame.url)
      )
        throw new Error("Untrusted desktop caller");
      if (!payload || typeof payload !== "object" || Array.isArray(payload))
        throw new Error("Invalid request");
      return { ok: true, result: await entry.dispatch(type, payload) };
    } catch (error) {
      return {
        ok: false,
        error: error instanceof Error ? error.message : error,
      };
    }
  });

  ipcMain.handle("colony:updater", async (event, action) => {
    const entry = windows.get(event.sender.id);
    if (
      !entry ||
      event.senderFrame !== entry.window.webContents.mainFrame ||
      !trusted(event.senderFrame.url)
    ) {
      throw new Error("Untrusted desktop updater caller");
    }
    if (!updaterService) return { state: "unavailable" };
    if (action === "status") return updaterService.snapshot();
    if (action === "check") return updaterService.check();
    if (action === "install") return updaterService.installAndRelaunch();
    throw new Error("Invalid updater action");
  });

  ipcMain.handle(SS_CHANNEL, (event, action) => {
    const entry = windows.get(event.sender.id);
    if (
      !entry ||
      entry.label !== "main" ||
      event.senderFrame !== entry.window.webContents.mainFrame ||
      !trusted(event.senderFrame.url)
    ) {
      throw new Error("Untrusted desktop sign-in caller");
    }
    if (action === "take-link") return authLinks.take();
    if (action === "config") return { apiBase: ssApiBase };
    throw new Error("Invalid sign-in action");
  });

  ipcMain.handle("colony:browser", async (event, action, payload = {}) => {
    try {
      const entry = windows.get(event.sender.id);
      if (
        entry?.label !== "main" ||
        event.senderFrame !== entry.window.webContents.mainFrame ||
        !trusted(event.senderFrame.url)
      ) {
        throw new Error("Untrusted browser host caller");
      }
      if (!payload || typeof payload !== "object" || Array.isArray(payload))
        throw new Error("Invalid browser request");
      return {
        ok: true,
        result: await browserHost.handleRequest(
          entry.window,
          event.sender,
          action,
          payload,
        ),
      };
    } catch (error) {
      return {
        ok: false,
        error:
          error instanceof Error ? error.message : "Browser operation failed",
      };
    }
  });

  ipcMain.handle(
    "colony:browser-broker",
    createBrowserBrokerIpcHandler({
      windows,
      trusted,
      getHost: () => browserAgentHost,
    }),
  );

  ipcMain.handle(
    BROWSER_SEND_RULES_CHANNEL,
    createBrowserSendRulesIpcHandler({
      windows,
      trusted,
      getHost: () => browserAgentHost,
      sendRules: browserSendRules,
      onChange: ({ businessId, origins }) => {
        for (const entry of windows.values()) {
          if (
            entry.label === "main" &&
            !entry.window.isDestroyed() &&
            !entry.window.webContents.isDestroyed()
          )
            entry.window.webContents.send(BROWSER_SEND_RULES_CHANGED_CHANNEL, {
              businessId,
              origins,
            });
        }
      },
    }),
  );

  // Closing the main window keeps the app on macOS and quits it elsewhere. During a quit,
  // an update included, the window really closes.
  window.on("close", (event) =>
    quitCoordinator.handleWindowClose(event, window),
  );

  await host.ready;
  protocol.handle(
    "buzz-media",
    createBuzzMediaProtocolHandler({
      host,
      fetch: (url, options) => net.fetch(url, options),
    }),
  );
  await deepLinks.setHost(host).catch((error) => {
    console.error(
      "Colony native deep-link delivery failed:",
      error instanceof Error ? error.message : error,
    );
  });
  // Native code (tray, menus, notifications, huddle) drives windows here.
  const handlers = {
    [SHELL_EVENTS.showWindow]: () => revealWindow(),
    [SHELL_EVENTS.quit]: () => void quitApp(),
    [SHELL_EVENTS.windowAction]: (payload) =>
      applyWindowAction(window, payload?.action, screen),
    [SHELL_EVENTS.vibrancy]: (payload) => {
      if (process.platform !== "darwin") return;
      window.setVibrancy(
        payload?.enabled ? payload.material || "under-window" : null,
      );
    },
    [SHELL_EVENTS.openHuddle]: (payload) => {
      const label = `huddle-${payload?.channelId}`;
      if (!validWindowLabel(label)) return;
      const existing = windowByLabel(label);
      if (existing) {
        existing.window.show();
        existing.window.focus();
        return;
      }
      const huddle = openWindow(label, {
        width: 960,
        height: 720,
        minWidth: 720,
        minHeight: 520,
        title: "Huddle",
      });
      huddle.window.on("close", () => void huddle.dispose());
      void huddle.load(appUrl).then(() => huddle.window.show());
    },
    [SHELL_EVENTS.closeHuddle]: (payload) => {
      const entry = windowByLabel(`huddle-${payload?.channelId}`);
      if (entry && !entry.window.isDestroyed()) entry.window.close();
    },
  };
  const subscriptions = new Map();
  host.on("event", (message) =>
    subscriptions.get(message.id)?.(message.payload),
  );
  for (const [event, handler] of Object.entries(handlers)) {
    const id = host.nextId();
    subscriptions.set(id, handler);
    await host.request("listen", { event }, id);
  }

  if (smoke) {
    const relay = await host.request("invoke", {
      command: "get_default_relay_url",
      args: {},
    });
    if (typeof relay !== "string" || !relay)
      throw new Error("Native host returned no default relay URL");
  }

  await main.load(appUrl);
  if (smoke) {
    console.log("colony-electron-smoke: ok");
    quitCoordinator.markQuitting();
    await shutdown();
    app.exit(0);
    return;
  }
  // Automated runs must never steal focus or keystrokes from the person
  // using this machine.
  if (process.env.COLONY_ELECTRON_BACKGROUND === "1") window.showInactive();
  else window.show();
}

async function shutdown() {
  try {
    await browserAgentHost?.stop();
  } finally {
    try {
      await chatGptRuntime?.close();
    } finally {
      if (host) {
        try {
          await host.close();
        } catch (error) {
          console.error(
            "Colony native host shutdown:",
            error instanceof Error ? error.message : error,
          );
        }
      }
    }
  }
}

// Quitting from the dock menu or Cmd+Q must also stop the native host.
app.on("before-quit", (event) => quitCoordinator.handleBeforeQuit(event));
app.on("activate", () => {
  revealWindow();
  void deepLinks.retryPending().catch((error) => {
    console.error(
      "Colony native deep-link retry failed:",
      error instanceof Error ? error.message : error,
    );
  });
});
app.on("window-all-closed", () => quitCoordinator.handleAllWindowsClosed());

if (primaryInstance)
  void boot().catch(async (error) => {
    console.error(
      "Colony Electron startup failed:",
      error instanceof Error ? error.message : error,
    );
    quitCoordinator.markQuitting();
    await shutdown();
    app.exit(1);
  });
