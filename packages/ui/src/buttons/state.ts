import { type MouseEvent, useEffect, useRef } from "react";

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
 */
export function useLoadingBox<T extends HTMLElement>(loading: boolean) {
  const ref = useRef<T | null>(null);
  const box = useRef<Pinned>(null);
  useEffect(() => {
    const element = ref.current;
    if (loading || !element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver((entries) => {
      const size = entries[entries.length - 1]?.borderBoxSize?.[0];
      if (size) box.current = { width: size.inlineSize, height: size.blockSize };
    });
    observer.observe(element, { box: "border-box" });
    return () => observer.disconnect();
  }, [loading]);
  return { ref, pinned: loading ? box.current : null };
}
