import { useCallback, useEffect, useRef, useState } from "react";

/** After a tap on "send the link" the button waits this long before it can be tapped again (the server does the same). */
export const SEND_LINK_COOLDOWN_MS = 5000;

/**
 * A button that locks itself for `ms` after a tap: `locked` is true from `lock()` until the time is up, so a second tap in
 * that time does nothing. `unlock()` lets the next tap through at once (a post that failed sent nothing, so there is
 * nothing to wait for). The timer is cleared when the screen goes away.
 */
export function useCooldown(ms: number) {
  const [locked, setLocked] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const clear = useCallback(() => {
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = null;
  }, []);

  const unlock = useCallback(() => {
    clear();
    setLocked(false);
  }, [clear]);

  const lock = useCallback(() => {
    clear();
    setLocked(true);
    timer.current = setTimeout(() => {
      timer.current = null;
      setLocked(false);
    }, ms);
  }, [clear, ms]);

  useEffect(() => clear, [clear]);

  return { locked, lock, unlock };
}
