import { useRef, useState } from "react";

/**
 * Runs an action that may take a while, one at a time. While its promise is pending `pending` is true and `run` does nothing,
 * so a double click sends once. It is locked by the promise, never by anything the person can change meanwhile. The lock is
 * released when the promise settles, resolved or rejected (a rejection is the caller's to show: it made the promise), and at
 * once when the action returns nothing. An action that throws releases the lock and the error goes on.
 */
export function useGuardedAction<Args extends unknown[]>(
  action: ((...args: Args) => Promise<void> | void) | undefined,
) {
  const [pending, setPending] = useState(false);
  // A ref beside the state, so two clicks before a render still send once.
  const inFlight = useRef(false);
  const run = (...args: Args) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    const release = () => {
      inFlight.current = false;
      setPending(false);
    };
    let result: Promise<void> | void;
    try {
      result = action?.(...args);
    } catch (error) {
      release();
      throw error;
    }
    if (result && typeof result.then === "function") {
      result.then(release, release);
    } else {
      release();
    }
  };
  return { run, pending };
}
