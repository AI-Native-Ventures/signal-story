import type { MouseEvent, ReactNode } from "react";
import { Icon, type IconName } from "../icons/Icon.tsx";
import { Spinner } from "./Spinner.tsx";
import { linkProps } from "./link.ts";
import { type PreviewState, swallowClick, useLoadingBox } from "./state.ts";

/**
 * The button geometries on the approved boards (component-states.json). The number is the drawn height.
 * Admin sizes are drawn at the height plus the border (an `<a>` with a 1.5px border), phone sizes include it.
 * phone-tile is the photo action tile (client/Photos): 120 high, the icon above the label, tiles share a row equally.
 */
export type ButtonSize =
  | "admin-40"
  | "admin-36"
  | "admin-34"
  | "phone-56"
  | "phone-48"
  | "phone-44"
  | "phone-text"
  | "phone-tile";

/**
 * primary: accent fill, ink text. secondary: white, ink border. quiet: white, hairline border.
 * ghost: text only, underlined. dangerText: ghost in the danger colour. onDark: white outline on the dark bar.
 */
export type ButtonVariant = "primary" | "secondary" | "quiet" | "ghost" | "dangerText" | "onDark";

/** Sizes whose width follows the label, so the loading look pins them to the box they had. */
const AUTO_WIDTH: ReadonlySet<ButtonSize> = new Set(["admin-40", "admin-36", "admin-34", "phone-44"]);
/** Sizes where the ring replaces the label (the label stays for screen readers). The others show the ring before it. */
const RING_REPLACES_LABEL: ReadonlySet<ButtonSize> = new Set(["admin-36", "admin-34", "phone-44"]);

const ICON_PX: Record<ButtonSize, number> = {
  "admin-40": 16,
  "admin-36": 16,
  "admin-34": 16,
  "phone-56": 20,
  "phone-48": 20,
  "phone-44": 20,
  "phone-text": 20,
  "phone-tile": 30,
};

export type ButtonProps = {
  size: ButtonSize;
  variant?: ButtonVariant;
  /** Drawn before the label. While loading the ring takes its place. */
  icon?: IconName;
  /** Shows the ring, sets `aria-busy="true"`, ignores clicks, and keeps the box it had. */
  loading?: boolean;
  /** Looks disabled and ignores clicks. Stays focusable (`aria-disabled`), so a screen reader can find it. */
  disabled?: boolean;
  /** Fills the width of its container. The phone CTA sizes always do. */
  fullWidth?: boolean;
  /** Gets the raw click. When `href` is set, call `preventDefault()` only if `isPlainLeftClick(event)`, so Cmd-click and Ctrl-click still open a new tab. */
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Renders a link (`<a>`) that looks like the button. Dropped while disabled, so the link cannot be followed. */
  href?: string;
  type?: "button" | "submit";
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  children: ReactNode;
};

export function Button({
  size,
  variant = "primary",
  icon,
  loading = false,
  disabled = false,
  fullWidth = false,
  onClick,
  href,
  type = "button",
  previewState,
  children,
}: ButtonProps) {
  const { ref, pinned } = useLoadingBox<HTMLButtonElement & HTMLAnchorElement>(loading);
  const blocked = disabled || loading;
  const hideLabel = loading && RING_REPLACES_LABEL.has(size);
  const pin = pinned && AUTO_WIDTH.has(size) ? { width: pinned.width, height: pinned.height } : undefined;

  const common = {
    ref,
    className: "ss-button",
    "data-size": size,
    "data-variant": variant,
    "data-loading": loading ? "true" : undefined,
    "data-full-width": fullWidth ? "true" : undefined,
    "data-preview": previewState,
    "aria-busy": loading ? true : undefined,
    "aria-disabled": disabled ? true : undefined,
    style: pin,
    onClick: (event: MouseEvent<HTMLElement>) => {
      if (swallowClick(event, blocked)) return;
      onClick?.(event);
    },
  };

  const content = (
    <>
      {loading ? <Spinner /> : icon ? <Icon name={icon} size={ICON_PX[size]} /> : null}
      <span className={hideLabel ? "ss-button__label ss-button__label--hidden" : "ss-button__label"}>{children}</span>
    </>
  );

  if (href !== undefined) {
    return (
      <a {...common} {...linkProps({ href, disabled, blocked, onClick })}>
        {content}
      </a>
    );
  }
  return (
    <button {...common} type={type}>
      {content}
    </button>
  );
}
