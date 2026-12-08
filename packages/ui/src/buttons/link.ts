import type { AnchorHTMLAttributes, KeyboardEvent, MouseEvent } from "react";
import { swallowClick } from "./state.ts";

/**
 * True for a plain left click (and for the click a keyboard Enter makes): no Cmd, Ctrl, Shift or Alt held.
 * Those modified clicks mean "open in a new tab or window" and belong to the browser. A router handler must call
 * `preventDefault()` only when this is true, or Cmd-click on a link stops opening a new tab. A middle click never
 * reaches a `click` handler (it is an `auxclick`), so the button number is checked only as a guard.
 */
export function isPlainLeftClick(
  event: Pick<MouseEvent, "button" | "metaKey" | "ctrlKey" | "shiftKey" | "altKey">,
): boolean {
  return event.button === 0 && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey;
}

/**
 * The click handler of an `onNavigate` prop: calls `onNavigate(id, event)` for a plain left click only. A modified
 * click is left to the browser, which opens the link's `href` in a new tab or window.
 */
export function navigateClick<Id extends string>(
  id: Id,
  onNavigate: ((id: Id, event: MouseEvent<HTMLElement>) => void) | undefined,
): (event: MouseEvent<HTMLElement>) => void {
  return (event) => {
    if (isPlainLeftClick(event)) onNavigate?.(id, event);
  };
}

type LinkOptions = {
  href: string;
  /** Looks disabled: no `href`, still a focusable link for assistive technology, and nothing it does reaches a handler. */
  disabled: boolean;
  /** Clicks are swallowed while true. Defaults to `disabled`; a loading link is blocked but keeps its `href`. */
  blocked?: boolean;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
};

/**
 * The attributes of every link in the library (`<a>`). One place, so a disabled link is the same everywhere and
 * matches the Button disabled contract (`aria-disabled`, still focusable, so a screen reader can find it):
 * - enabled: `href` and the consumer's `onClick`, which receives the raw event (see `isPlainLeftClick`);
 * - disabled: no `href` (it cannot be followed), but `role="link"` (an `<a>` without `href` has no role),
 *   `aria-disabled="true"` and `tabIndex` 0, so VoiceOver reads a dimmed link and Tab can land on it. A click and
 *   Enter do nothing and never reach `onClick`.
 */
export function linkProps({
  href,
  disabled,
  blocked = disabled,
  onClick,
}: LinkOptions): AnchorHTMLAttributes<HTMLAnchorElement> {
  return {
    href: disabled ? undefined : href,
    role: disabled ? "link" : undefined,
    tabIndex: disabled ? 0 : undefined,
    "aria-disabled": disabled ? true : undefined,
    onClick: (event) => {
      if (swallowClick(event, blocked)) return;
      onClick?.(event);
    },
    onKeyDown: disabled
      ? (event: KeyboardEvent<HTMLAnchorElement>) => {
          if (event.key === "Enter") event.preventDefault();
        }
      : undefined,
  };
}
