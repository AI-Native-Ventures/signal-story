import type { ComputerServices } from "../computer/ComputerServices.tsx";
import type { FirstRunDone } from "../computer/firstRun.ts";

/**
 * The computer services the running app provides to SsShell (the signed relay calls, the native host, who is signed in).
 *
 * P1-T14b plugs in here: it builds the real ComputerApi and NativeHost and returns them. Until then this returns
 * `undefined`, so `/first-run` renders nothing outside a test that supplies its own services.
 */
export function useAppComputerServices(): ComputerServices | undefined {
  return undefined;
}

/**
 * Takes over what the first run hands back when its five steps are done: the running heartbeat, which the app keeps going
 * for as long as it is open. P1-T14b replaces this with the heartbeat owner. Until then the heartbeat object is kept alive
 * here (nothing else holds it) and not stopped.
 */
let firstRun: FirstRunDone | undefined;
export function keepFirstRun(done: FirstRunDone): void {
  firstRun = done;
}

/** What the app holds from the first run (for tests and for T14b's owner to read). */
export function heldFirstRun(): FirstRunDone | undefined {
  return firstRun;
}
