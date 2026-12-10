/**
 * Decides when a window may really close and when the app may quit.
 *
 * Three things ask the app to go away: the person (Cmd+Q, the dock menu), the app itself (tray
 * Quit, a clean native-host exit) and the updater. All three end the same way: the native host
 * is stopped, every window is allowed to close, then the app quits.
 *
 * The updater is the one that went wrong. On macOS `quitAndInstall` closes every window and
 * only quits, installs and reopens once all of them are closed. It does not go through
 * `before-quit`. The window's close handler keeps the window on macOS (it hides it, so the app
 * can be reopened from the dock), so during an update the app never quit: the installer waited
 * for ever, the window was gone, and in full screen the person was left with a black screen.
 * When they quit and reopened by hand, the installer saw the app running again and gave up, so
 * the same update was offered again the next time.
 */

/** Longest the cleanup before a quit may take. After it the app quits anyway. */
export const QUIT_TEARDOWN_TIMEOUT_MS = 15_000;
/**
 * How long the updater gets to quit the app itself once the cleanup is done. It quits after it
 * has told the installer to reopen the app; quitting first can lose that. If it never quits
 * (it found no update to install after all), the app quits anyway instead of staying alive
 * with no window.
 */
export const UPDATE_QUIT_GRACE_MS = 10_000;

/**
 * @param {object} options
 * @param {{ quit(): void }} options.app
 * @param {{ on(event: string, listener: () => void): unknown }} options.updateEvents
 *   Electron's own `autoUpdater`. It emits `before-quit-for-update` right before the updater
 *   closes the windows (macOS) or quits (Windows and Linux, through electron-updater).
 * @param {string} options.platform `process.platform`.
 * @param {() => boolean} options.hasHost Whether a native host is running and must be stopped.
 * @param {() => Promise<void>} options.teardown Stops the native host and everything else that
 *   must not outlive the app. Runs once.
 */
export function createQuitCoordinator({
  app,
  updateEvents,
  platform,
  hasHost,
  teardown,
  teardownTimeoutMs = QUIT_TEARDOWN_TIMEOUT_MS,
  updateQuitGraceMs = UPDATE_QUIT_GRACE_MS,
  setTimeoutImpl = setTimeout,
  clearTimeoutImpl = clearTimeout,
  logError = console.error,
}) {
  /** A quit is under way: windows really close. */
  let quitting = false;
  /** The native host is stopped: a quit may pass. */
  let cleanedUp = false;
  /** The updater asked for this quit and will ask the app to terminate itself. */
  let updating = false;
  /** A quit reached `before-quit` while the cleanup was still running. */
  let quitAsked = false;
  let running = null;
  let graceTimer = null;

  async function boundedTeardown() {
    let timer = null;
    const deadline = new Promise((resolve) => {
      timer = setTimeoutImpl(() => {
        timer = null;
        logError(
          `Signal Story quit cleanup did not finish in ${teardownTimeoutMs} ms; quitting anyway.`,
        );
        resolve();
      }, teardownTimeoutMs);
    });
    try {
      await Promise.race([teardown(), deadline]);
    } catch (error) {
      // A cleanup that failed must not keep the app alive: there is nothing to retry once a
      // quit was asked for, and a stuck app is what this module exists to prevent.
      logError(
        "Signal Story quit cleanup failed:",
        error instanceof Error ? error.message : error,
      );
    } finally {
      if (timer !== null) clearTimeoutImpl(timer);
    }
  }

  function finish() {
    cleanedUp = true;
    if (!updating || quitAsked) {
      app.quit();
      return;
    }
    graceTimer = setTimeoutImpl(() => {
      graceTimer = null;
      logError("The updater did not quit Signal Story; quitting now.");
      app.quit();
    }, updateQuitGraceMs);
  }

  /**
   * Stop everything, then quit. Safe to call any number of times; every caller gets the same
   * run. Windows may close from the moment this is called.
   */
  function quit() {
    if (running) return running;
    quitting = true;
    running = boundedTeardown().then(finish);
    return running;
  }

  /**
   * The app is going away without a cleanup run by this module (the smoke run and a failed
   * start stop the host themselves and exit). Lets windows close and quits pass.
   */
  function markQuitting() {
    quitting = true;
    cleanedUp = true;
  }

  /** Take a window off the screen but keep it, so the app can be reopened from the dock. */
  function hideWindow(window) {
    // Hiding a full-screen window leaves its Space on screen, black. Leave full screen first.
    if (window.isFullScreen?.()) {
      window.once("leave-full-screen", () => {
        if (!quitting && !window.isDestroyed?.()) window.hide();
      });
      window.setFullScreen(false);
      return;
    }
    window.hide();
  }

  /** The `close` event of an app window. */
  function handleWindowClose(event, window) {
    // Quitting, for any reason including an update: the window really closes.
    if (quitting) return;
    event.preventDefault();
    // macOS keeps the app running so it can be reopened from the dock or tray; elsewhere
    // closing the main window quits.
    if (platform === "darwin") {
      hideWindow(window);
      return;
    }
    void quit();
  }

  /** The `before-quit` event of the app: no quit gets past a running native host. */
  function handleBeforeQuit(event) {
    if (cleanedUp || !hasHost()) {
      if (graceTimer !== null) clearTimeoutImpl(graceTimer);
      graceTimer = null;
      return;
    }
    event.preventDefault();
    quitAsked = true;
    void quit();
  }

  /** The `window-all-closed` event of the app. */
  function handleAllWindowsClosed() {
    // During an update the updater quits the app, after it told the installer to reopen it.
    if (updating) return;
    app.quit();
  }

  updateEvents.on("before-quit-for-update", () => {
    updating = true;
    void quit();
  });

  return {
    quit,
    markQuitting,
    handleWindowClose,
    handleBeforeQuit,
    handleAllWindowsClosed,
    isQuitting: () => quitting,
  };
}
