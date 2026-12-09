import { type MouseEvent, useCallback, useEffect, useRef } from "react";

/**
 * Story-only: draws a state that the browser cannot hold still (hover, pressed, keyboard focus), so a
 * screenshot can be compared with the approved states board. Real use never sets it.
 */
export type PreviewState = "hover" | "pressed" | "focus";

/** Stops a click on a disabled or busy control. Returns true when the click was swallowed. */
export function swallowClick(event: MouseEvent<HTMLElement>, blocked: boolean): boolean {
  if (!blocked) return false;
  event.preventDefault();
  event.stopPropagation();
  return true;
}

export type Pinned = { width: number; height: number } | null;

/**
 * Remembers the control's last rendered box while it is not loading. The loading look then pins to that
 * exact box, so a button that starts loading keeps its width and height (the label may be swapped for a ring).
 * Before any measurement (a story that starts in the loading state) the CSS widths from the tokens apply.
 *
 * The box comes from a ResizeObserver, not from a measurement on every commit: reading the box in a layout effect
 * forced a layout for every button on every render (50 row links meant 50 forced layouts per parent render) and went
 * stale when the container resized without a render. The observer reports after layout, so nothing is forced, and it
 * keeps the box current while the control is idle. It stops while loading, so the loading look never overwrites it.
 *
 * Two rules keep the stored box real. A hidden or detached element reports 0 x 0, which is ignored (a control hidden
 * by CSS alone when loading starts keeps the box it had). The element is observed through a callback ref, so when the
 * element changes while idle (an `href` toggling swaps `<a>` and `<button>`) the new one is observed, not the removed one.
 * The returned `ref` is stable: pass it as the element's `ref`.
 */
export function useLoadingBox<T extends HTMLElement>(loading: boolean) {
  const element = useRef<T | null>(null);
  const observer = useRef<ResizeObserver | null>(null);
  const idle = useRef(!loading);
  const box = useRef<Pinned>(null);

  const stop = useCallback(() => {
    observer.current?.disconnect();
    observer.current = null;
  }, []);

  const start = useCallback(() => {
    stop();
    const target = element.current;
    if (!target || typeof ResizeObserver === "undefined") return;
    const next = new ResizeObserver((entries) => {
      const size = entries[entries.length - 1]?.borderBoxSize?.[0];
      if (size && size.inlineSize > 0 && size.blockSize > 0) box.current = { width: size.inlineSize, height: size.blockSize };
    });
    next.observe(target, { box: "border-box" });
    observer.current = next;
  }, [stop]);

  // Runs when React attaches, swaps or detaches the element.
  const ref = useCallback(
    (node: T | null) => {
      element.current = node;
      if (idle.current) start();
      else stop();
    },
    [start, stop],
  );

  useEffect(() => {
    idle.current = !loading;
    if (loading) stop();
    else start();
    return stop;
  }, [loading, start, stop]);

  return { ref, pinned: loading ? box.current : null };
}
