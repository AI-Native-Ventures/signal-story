import type { ComputerServices } from "../computer/ComputerServices.tsx";
import type { FirstRunDone } from "../computer/firstRun.ts";

/**
 * The computer services the running app provides to SsShell (the signed relay calls, the native host, who is signed in).
 *
 * P1-T14b plugs in here: it builds the real ComputerApi and NativeHost and returns them. Until then this returns
 * `undefined`, and the computer pages draw `ServicesWaiting` (plain words) instead of a blank page.
 */
export function useAppComputerServices(): ComputerServices | undefined {
  return undefined;
}

/**
 * The one owner of the heartbeat the first run starts, until P1-T14b brings the real owner. Single owner: the first heartbeat
 * handed over is kept and a second one is stopped on arrival (two loops would double every beat); `stopFirstRun` stops the
 * kept one, and the gate calls it when the app unmounts, so nothing keeps beating after the window is gone.
 */
let firstRun: FirstRunDone | undefined;

export function keepFirstRun(done: FirstRunDone): void {
  if (firstRun !== undefined) {
    if (firstRun.heartbeat !== done.heartbeat) done.heartbeat.stop();
    return;
  }
  firstRun = done;
}

/** Stops and forgets the heartbeat `keepFirstRun` holds. Safe to call with none held, and to call twice. */
export function stopFirstRun(): void {
  const held = firstRun;
  firstRun = undefined;
  held?.heartbeat.stop();
}

/** What the app holds from the first run (for tests and for T14b's owner to read). */
export function heldFirstRun(): FirstRunDone | undefined {
  return firstRun;
}
