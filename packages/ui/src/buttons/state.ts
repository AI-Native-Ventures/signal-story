import { type MouseEvent, useLayoutEffect, useRef } from "react";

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
 */
export function useLoadingBox<T extends HTMLElement>(loading: boolean) {
  const ref = useRef<T | null>(null);
  const box = useRef<Pinned>(null);
  useLayoutEffect(() => {
    if (loading || !ref.current) return;
    const rect = ref.current.getBoundingClientRect();
    box.current = { width: rect.width, height: rect.height };
  });
  return { ref, pinned: loading ? box.current : null };
}
