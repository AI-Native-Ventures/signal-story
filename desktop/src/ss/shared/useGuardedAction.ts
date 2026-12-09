import { useRef, useState } from "react";

/**
 * Runs an action that may take a while, one at a time. While its promise is pending `pending` is true and `run` does nothing,
 * so a double click sends once. It is locked by the promise, never by anything the person can change meanwhile. The lock is
 * released when the promise settles, resolved or rejected, and at once when the action returns nothing.
 *
 * A failure is never swallowed: a rejected promise or an action that throws releases the lock, is logged with
 * `console.error("<label> failed", error)`, and is kept in `error`, for the screen to show, until the next attempt starts and
 * clears it. `failed` says there is one (an error can be any value).
 */
export function useGuardedAction<Args extends unknown[]>(
  action: ((...args: Args) => Promise<void> | void) | undefined,
  /** Names the action in the log: "Approve all". */
  label: string,
) {
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<{ error: unknown } | undefined>(
    undefined,
  );
  // A ref beside the state, so two clicks before a render still send once.
  const inFlight = useRef(false);
  const run = (...args: Args) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    setFailure(undefined);
    const release = () => {
      inFlight.current = false;
      setPending(false);
    };
    const fail = (error: unknown) => {
      console.error(`${label} failed`, error);
      release();
      setFailure({ error });
    };
    let result: Promise<void> | void;
    try {
      result = action?.(...args);
    } catch (error) {
      fail(error);
      return;
    }
    if (result && typeof result.then === "function") {
      result.then(release, fail);
    } else {
      release();
    }
  };
  return {
    run,
    pending,
    failed: failure !== undefined,
    error: failure?.error,
  };
}
