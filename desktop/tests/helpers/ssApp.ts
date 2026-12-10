// Launches the real Signal Story app (Electron main process, renderer, native host) for the sign-in end to end check and
// the screen pixel check. Nothing here mocks the app: the page the test drives is the one a person gets.
//
//   SS_APP_PATH             the installed app's executable (the canary, on macOS and Windows). Unset: the app from
//                           this checkout (electron/main.mjs).
//   COLONY_NATIVE_HOST      the built colony-native-host binary (checkout mode only; the installed app carries its own)
//   COLONY_ELECTRON_DEV_URL a running Vite dev server for the renderer (checkout mode; without it dist/ must be built)
//
// `SS_API_BASE` (passed as `apiBase`) is where the app talks to the relay: a fixture server or a local relay.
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
  const userDataDir = mkdtempSync(path.join(os.tmpdir(), "ss-app-"));
  const installed = process.env.SS_APP_PATH;
  const env: Record<string, string> = {
    ...(process.env as Record<string, string>),
    SS_API_BASE: options.apiBase,
    COLONY_ELECTRON_BACKGROUND: "1",
    COLONY_ELECTRON_USER_DATA: userDataDir,
  };

  let application: ElectronApplication;
  if (installed) {
    if (!existsSync(installed)) {
      throw new Error(`SS_APP_PATH does not exist: ${installed}`);
    }
    application = await electron.launch({
      executablePath: installed,
      env,
      timeout: 120_000,
    });
  } else {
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
    application = await electron.launch({
      cwd: desktopRoot,
      args: [path.join(desktopRoot, "electron", "main.mjs")],
      env: { ...env, COLONY_NATIVE_HOST: nativeHost },
      timeout: 120_000,
    });
  }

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
        rmSync(userDataDir, { recursive: true, force: true });
      }
    },
  };
  if (options.width) {
    await app.resizeContent(options.width, options.height ?? 900);
  }
  return app;
}
