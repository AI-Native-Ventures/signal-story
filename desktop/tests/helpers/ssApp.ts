// Launches the real Signal Story app (Electron main process, renderer, native host) from this checkout for the sign-in
// end to end check and the screen pixel check. Nothing here mocks the app: the page the test drives is the one a person
// gets.
//
// NO KEYCHAIN. A launch must never reach the macOS Keychain (every rebuilt binary has a new signature, so each touch is a
// fresh prompt for the owner). Three things together keep it away, and each launch sets all three:
//   1. BUZZ_PRIVATE_KEY is a fresh random key per launch. The native host takes its identity from it and never opens a
//      key store; a second computer in the same test gets its own key.
//   2. Chromium runs with --use-mock-keychain, so Electron's own cookie and storage encryption uses an in-memory key.
//   3. COLONY_NATIVE_HOST must be a host built WITHOUT the system-keyring feature
//      (cargo build --no-default-features --features electron-host --bin colony-native-host). Under the default
//      feature the host reads the OS key store for agent secrets and boot migrations even when BUZZ_PRIVATE_KEY is set.
//      Set SS_E2E_HOST_WITHOUT_KEYRING=1 to say the host was built that way; without it this helper refuses to launch.
// An installed (packaged) app is not launched from here: it carries a host with the key store on, and it refuses a key
// from the environment on purpose.
//
//   COLONY_NATIVE_HOST      the built colony-native-host binary (no system-keyring)
//   COLONY_ELECTRON_DEV_URL a running Vite dev server for the renderer (without it dist/ must be built)
//
// `SS_API_BASE` (passed as `apiBase`) is where the app talks to the relay: a fixture server or a local relay.
import { randomBytes } from "node:crypto";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  type ElectronApplication,
  type Page,
  _electron as electron,
} from "@playwright/test";

const desktopRoot = path.resolve(import.meta.dirname, "../..");

export type SsApp = {
  application: ElectronApplication;
  page: Page;
  userDataDir: string;
  /** Hand the app a `signalstory://` link the way the OS does (open-url on macOS, a second instance on Windows). */
  openDeepLink(url: string): Promise<void>;
  /** Make the window's content `width` by `height`, and wait until the page reports that size. */
  resizeContent(width: number, height: number): Promise<void>;
  close(): Promise<void>;
};

export type LaunchOptions = {
  /** Where the app talks to the relay (`SS_API_BASE`). */
  apiBase: string;
  /** Content width of the window. Default 1440, the width admin screens are designed at. */
  width?: number;
  height?: number;
};

export async function launchApp(options: LaunchOptions): Promise<SsApp> {
  if (process.env.SS_E2E_HOST_WITHOUT_KEYRING !== "1") {
    throw new Error(
      "Refusing to launch: set SS_E2E_HOST_WITHOUT_KEYRING=1 once COLONY_NATIVE_HOST is a host built with " +
        "--no-default-features (no system-keyring), so no launch can reach the macOS Keychain.",
    );
  }
  const nativeHost = process.env.COLONY_NATIVE_HOST;
  if (!nativeHost || !existsSync(nativeHost)) {
    throw new Error(
      `COLONY_NATIVE_HOST must point to the built colony-native-host binary, got ${nativeHost ?? "unset"}`,
    );
  }
  if (
    !process.env.COLONY_ELECTRON_DEV_URL &&
    !existsSync(path.join(desktopRoot, "dist", "index.html"))
  ) {
    throw new Error(
      "No renderer: set COLONY_ELECTRON_DEV_URL to a running Vite dev server, or build dist/ first.",
    );
  }

  const userDataDir = mkdtempSync(path.join(os.tmpdir(), "ss-app-"));
  const env: Record<string, string> = {
    ...(process.env as Record<string, string>),
    SS_API_BASE: options.apiBase,
    COLONY_ELECTRON_BACKGROUND: "1",
    COLONY_ELECTRON_USER_DATA: userDataDir,
    COLONY_NATIVE_HOST: nativeHost,
    // This computer's own device key, new on every launch: never the developer's, never shared with a second computer.
    BUZZ_PRIVATE_KEY: randomBytes(32).toString("hex"),
  };

  const application: ElectronApplication = await electron.launch({
    cwd: desktopRoot,
    args: [
      "--use-mock-keychain",
      // One device pixel per CSS pixel, as the boards are drawn, whatever screen the check runs on.
      "--force-device-scale-factor=1",
      path.join(desktopRoot, "electron", "main.mjs"),
    ],
    env,
    timeout: 120_000,
  });

  const page = await application.firstWindow();
  await page.waitForLoadState("domcontentloaded", { timeout: 60_000 });

  const app: SsApp = {
    application,
    page,
    userDataDir,
    async openDeepLink(url) {
      await application.evaluate(
        ({ app: electronApp }, { link, platform }) => {
          if (platform === "darwin") {
            electronApp.emit("open-url", { preventDefault() {} }, link);
          } else {
            electronApp.emit(
              "second-instance",
              {},
              ["Signal Story", link],
              process.cwd(),
              {},
            );
          }
        },
        { link: url, platform: process.platform },
      );
    },
    async resizeContent(width, height) {
      await application.evaluate(
        ({ BrowserWindow }, size) => {
          const window = BrowserWindow.getAllWindows()[0];
          window.setMinimumSize(1, 1);
          window.setContentSize(size.width, size.height);
        },
        { width, height },
      );
      await page.waitForFunction(
        (size) =>
          window.innerWidth === size.width &&
          window.innerHeight === size.height,
        { width, height },
        { timeout: 15_000 },
      );
    },
    async close() {
      const startedAt = Date.now();
      try {
        // The app stops its native host before it quits (bounded at 15s). Past that, end the process: a test must
        // never hang on teardown.
        const exited = new Promise<void>((resolve) =>
          application.process().once("exit", () => resolve()),
        );
        const closed = application.close().catch(() => undefined);
        const patience = new Promise<"late">((resolve) =>
          setTimeout(() => resolve("late"), 30_000),
        );
        if ((await Promise.race([closed, patience])) === "late") {
          application.process().kill("SIGKILL");
          await Promise.race([exited, closed]);
        }
      } finally {
        console.log(`ssApp.close took ${Date.now() - startedAt} ms`);
        rmSync(userDataDir, { recursive: true, force: true });
      }
    },
  };
  if (options.width) {
    await app.resizeContent(options.width, options.height ?? 900);
  }
  return app;
}
