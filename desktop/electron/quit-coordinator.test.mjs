import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import test from "node:test";
import {
  createQuitCoordinator,
  QUIT_TEARDOWN_TIMEOUT_MS,
  UPDATE_QUIT_GRACE_MS,
} from "./quit-coordinator.mjs";

function fakeEvent() {
  return {
    defaultPrevented: false,
    preventDefault() {
      this.defaultPrevented = true;
    },
  };
}

function fakeWindow({ fullScreen = false } = {}) {
  const emitter = new EventEmitter();
  const calls = [];
  let isFull = fullScreen;
  return {
    calls,
    emitter,
    hide: () => calls.push("hide"),
    isDestroyed: () => false,
    isFullScreen: () => isFull,
    setFullScreen: (value) => {
      calls.push(`setFullScreen:${value}`);
      isFull = value;
    },
    once: (event, listener) => emitter.once(event, listener),
  };
}

/** A coordinator wired to fakes, with a cleanup the test finishes by hand. */
function setup({ platform = "darwin", hasHost = true } = {}) {
  const app = {
    quits: 0,
    quit() {
      this.quits += 1;
    },
  };
  const updateEvents = new EventEmitter();
  const timers = new Map();
  let nextTimer = 1;
  const errors = [];
  const cleanup = { calls: 0, resolve: null, reject: null };
  const coordinator = createQuitCoordinator({
    app,
    updateEvents,
    platform,
    hasHost: () => hasHost,
    teardown: () => {
      cleanup.calls += 1;
      return new Promise((resolve, reject) => {
        cleanup.resolve = resolve;
        cleanup.reject = reject;
      });
    },
    setTimeoutImpl: (callback, ms) => {
      const id = nextTimer;
      nextTimer += 1;
      timers.set(id, { callback, ms });
      return id;
    },
    clearTimeoutImpl: (id) => timers.delete(id),
    logError: (...args) => errors.push(args.join(" ")),
  });
  /** Fire the pending timer that was set for `ms`. */
  const fireTimer = (ms) => {
    const found = [...timers].find(([, timer]) => timer.ms === ms);
    assert.ok(found, `a ${ms} ms timer is pending`);
    timers.delete(found[0]);
    found[1].callback();
  };
  const pendingTimers = () => [...timers.values()].map((timer) => timer.ms);
  /** Let the promise chain behind the cleanup run. */
  const settle = () => new Promise((resolve) => setImmediate(resolve));
  return {
    app,
    updateEvents,
    coordinator,
    cleanup,
    errors,
    fireTimer,
    pendingTimers,
    settle,
  };
}

test("an update closes the window for real instead of hiding it", () => {
  // GUARD: the `quitting` check in `handleWindowClose`, set by the `before-quit-for-update`
  // listener. Electron's updater closes every window and only quits, installs and reopens once
  // all of them are closed. A window that is kept (hidden) leaves the app running for ever with
  // the installer waiting: the black screen after "Update now".
  const { coordinator, updateEvents } = setup();
  const window = fakeWindow();

  // Before an update, closing the window on macOS only hides it.
  const ordinary = fakeEvent();
  coordinator.handleWindowClose(ordinary, window);
  assert.equal(ordinary.defaultPrevented, true);
  assert.deepEqual(window.calls, ["hide"]);

  updateEvents.emit("before-quit-for-update");
  const forUpdate = fakeEvent();
  coordinator.handleWindowClose(forUpdate, window);
  assert.equal(forUpdate.defaultPrevented, false, "the window must close");
  assert.deepEqual(window.calls, ["hide"], "and must not be hidden again");
  assert.equal(coordinator.isQuitting(), true);
});

test("an update stops the native host before the app quits, and the updater's quit is kept", async () => {
  // The updater asks the app to terminate as soon as every window is closed. That quit is held
  // until the native host is stopped, then carried out.
  const { app, coordinator, cleanup, updateEvents, settle, pendingTimers } =
    setup();
  updateEvents.emit("before-quit-for-update");
  assert.equal(cleanup.calls, 1);

  // Every window is closed: during an update the app does not quit by itself here.
  coordinator.handleAllWindowsClosed();
  assert.equal(app.quits, 0);

  // The updater's terminate arrives while the cleanup still runs.
  const terminate = fakeEvent();
  coordinator.handleBeforeQuit(terminate);
  assert.equal(terminate.defaultPrevented, true);
  assert.equal(app.quits, 0);
  assert.equal(cleanup.calls, 1, "the cleanup runs once");

  cleanup.resolve();
  await settle();
  assert.equal(app.quits, 1, "the held quit is carried out");
  assert.deepEqual(pendingTimers(), [], "nothing is left waiting");

  const final = fakeEvent();
  coordinator.handleBeforeQuit(final);
  assert.equal(final.defaultPrevented, false);
});

test("when the cleanup is done first, the app waits for the updater's own quit", async () => {
  // GUARD: `finish` does not quit during an update until the updater asked. The updater quits
  // after it told the installer to reopen the app; quitting first can lose that, and the person
  // is left to reopen by hand while the installer still runs.
  const { app, coordinator, cleanup, updateEvents, settle, pendingTimers } =
    setup();
  updateEvents.emit("before-quit-for-update");
  cleanup.resolve();
  await settle();
  assert.equal(app.quits, 0, "the app does not quit ahead of the updater");
  assert.deepEqual(pendingTimers(), [UPDATE_QUIT_GRACE_MS]);

  const terminate = fakeEvent();
  coordinator.handleBeforeQuit(terminate);
  assert.equal(terminate.defaultPrevented, false, "the updater's quit passes");
  assert.deepEqual(pendingTimers(), [], "the fallback is cancelled");
  assert.equal(app.quits, 0);
});

test("an updater that never quits does not leave the app running without a window", async () => {
  const { app, cleanup, updateEvents, settle, fireTimer, errors } = setup();
  updateEvents.emit("before-quit-for-update");
  cleanup.resolve();
  await settle();
  assert.equal(app.quits, 0);

  fireTimer(UPDATE_QUIT_GRACE_MS);
  assert.equal(app.quits, 1);
  assert.match(errors.join("\n"), /updater did not quit/u);
});

test("Cmd+Q stops the native host, then quits once", async () => {
  const { app, coordinator, cleanup, settle } = setup();
  const first = fakeEvent();
  coordinator.handleBeforeQuit(first);
  assert.equal(first.defaultPrevented, true);
  assert.equal(cleanup.calls, 1);

  // Windows close while the app quits.
  const window = fakeWindow();
  const closing = fakeEvent();
  coordinator.handleWindowClose(closing, window);
  assert.equal(closing.defaultPrevented, false);
  assert.deepEqual(window.calls, []);

  // An impatient second Cmd+Q changes nothing.
  const second = fakeEvent();
  coordinator.handleBeforeQuit(second);
  assert.equal(second.defaultPrevented, true);
  assert.equal(cleanup.calls, 1);
  assert.equal(app.quits, 0);

  cleanup.resolve();
  await settle();
  assert.equal(app.quits, 1);
  const final = fakeEvent();
  coordinator.handleBeforeQuit(final);
  assert.equal(final.defaultPrevented, false);
});

test("closing the window keeps the app on macOS and quits it elsewhere", async () => {
  const mac = setup({ platform: "darwin" });
  const macWindow = fakeWindow();
  const macClose = fakeEvent();
  mac.coordinator.handleWindowClose(macClose, macWindow);
  assert.equal(macClose.defaultPrevented, true);
  assert.deepEqual(macWindow.calls, ["hide"]);
  assert.equal(mac.cleanup.calls, 0, "the app keeps running");
  assert.equal(mac.coordinator.isQuitting(), false);

  const windows = setup({ platform: "win32" });
  const winWindow = fakeWindow();
  const winClose = fakeEvent();
  windows.coordinator.handleWindowClose(winClose, winWindow);
  assert.equal(winClose.defaultPrevented, true, "the host is stopped first");
  assert.deepEqual(winWindow.calls, []);
  assert.equal(windows.cleanup.calls, 1);
  windows.cleanup.resolve();
  await windows.settle();
  assert.equal(windows.app.quits, 1);

  // With every window closed and no update, the app quits as before.
  const plain = setup({ platform: "linux" });
  plain.coordinator.handleAllWindowsClosed();
  assert.equal(plain.app.quits, 1);
});

test("a full-screen window leaves full screen before it is hidden", () => {
  // GUARD: `hideWindow`. Hiding a window that is in full screen leaves its Space on screen,
  // black, with nothing in it.
  const { coordinator } = setup();
  const window = fakeWindow({ fullScreen: true });
  const close = fakeEvent();
  coordinator.handleWindowClose(close, window);
  assert.equal(close.defaultPrevented, true);
  assert.deepEqual(window.calls, ["setFullScreen:false"], "not hidden yet");

  window.emitter.emit("leave-full-screen");
  assert.deepEqual(window.calls, ["setFullScreen:false", "hide"]);
});

test("a full-screen window that was closing when a quit started is not hidden afterwards", () => {
  const { coordinator, updateEvents } = setup();
  const window = fakeWindow({ fullScreen: true });
  coordinator.handleWindowClose(fakeEvent(), window);
  updateEvents.emit("before-quit-for-update");
  window.emitter.emit("leave-full-screen");
  assert.deepEqual(window.calls, ["setFullScreen:false"]);
});

test("a cleanup that fails still ends in a quit", async () => {
  const { app, coordinator, cleanup, settle, errors } = setup();
  coordinator.handleBeforeQuit(fakeEvent());
  cleanup.reject(new Error("host would not stop"));
  await settle();
  assert.equal(app.quits, 1);
  assert.match(errors.join("\n"), /host would not stop/u);
});

test("a cleanup that hangs is cut off and the app quits", async () => {
  const { app, coordinator, settle, fireTimer, errors } = setup();
  coordinator.handleBeforeQuit(fakeEvent());
  assert.equal(app.quits, 0);
  fireTimer(QUIT_TEARDOWN_TIMEOUT_MS);
  await settle();
  assert.equal(app.quits, 1);
  assert.match(errors.join("\n"), /did not finish/u);
});

test("without a native host a quit passes straight away", () => {
  const { app, coordinator, cleanup } = setup({ hasHost: false });
  const event = fakeEvent();
  coordinator.handleBeforeQuit(event);
  assert.equal(event.defaultPrevented, false);
  assert.equal(cleanup.calls, 0);
  assert.equal(app.quits, 0);
});

test("a run that stops the host itself lets windows close and the quit pass", () => {
  const { coordinator, cleanup } = setup();
  coordinator.markQuitting();
  const close = fakeEvent();
  const window = fakeWindow();
  coordinator.handleWindowClose(close, window);
  assert.equal(close.defaultPrevented, false);
  assert.deepEqual(window.calls, []);
  const quit = fakeEvent();
  coordinator.handleBeforeQuit(quit);
  assert.equal(quit.defaultPrevented, false);
  assert.equal(cleanup.calls, 0);
});

test("the main process routes every way out of the app through the coordinator", async () => {
  // GUARD: the wiring in main.mjs. The rules above protect nothing if the window, the app and
  // the updater are not connected to them, or if a second handler decides for itself.
  const { readFile } = await import("node:fs/promises");
  const source = await readFile(new URL("./main.mjs", import.meta.url), "utf8");
  assert.match(
    source,
    /autoUpdater as nativeAutoUpdater,[\s\S]*?\} from "electron";/u,
    "the updater's quit signal comes from Electron's own autoUpdater",
  );
  assert.match(source, /updateEvents: nativeAutoUpdater,/u);
  assert.match(
    source,
    /window\.on\("close", \(event\) =>\s*quitCoordinator\.handleWindowClose\(event, window\),?\s*\);/u,
  );
  assert.match(
    source,
    /app\.on\("before-quit", \(event\) => quitCoordinator\.handleBeforeQuit\(event\)\);/u,
  );
  assert.match(
    source,
    /app\.on\("window-all-closed", \(\) => quitCoordinator\.handleAllWindowsClosed\(\)\);/u,
  );
  assert.doesNotMatch(
    source,
    /window\.hide\(\)|let quitting\b/u,
    "main.mjs keeps no close or quit rule of its own",
  );
});
