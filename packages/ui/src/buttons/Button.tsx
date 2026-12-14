import type { MouseEvent, ReactNode } from "react";
import { Icon, type IconName } from "../icons/Icon.tsx";
import { Spinner } from "./Spinner.tsx";
import { linkProps } from "./link.ts";
import { type PreviewState, swallowClick, useLoadingBox } from "./state.ts";

/**
 * The button geometries on the approved boards (component-states.json). The number is the drawn height.
 * Admin sizes are drawn at the height plus the border (an `<a>` with a 1.5px border), phone sizes include it.
 * phone-tile is the photo action tile (client/Photos): 120 high, the icon above the label, tiles share a row equally.
 * phone-56 with the secondary variant is the pair secondary: the outlined button beside a 56 high primary in a row of two
 * (client Approve, entrepreneur MyLink, Tip, ClientCare). It is 56 high too, 14 radius, 17/700, and the width follows the label
 * (or fills its half with `fullWidth`), where the phone-56 primary always fills its container.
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
export type ButtonVariant =
  | "primary"
  | "secondary"
  | "quiet"
  | "ghost"
  | "dangerText"
  | "onDark";

/** The geometry key: a size, or `phone-56-pair` for phone-56 in the secondary variant (the pair secondary). */
type Geometry = ButtonSize | "phone-56-pair";
const geometryOf = (size: ButtonSize, variant: ButtonVariant): Geometry =>
  size === "phone-56" && variant === "secondary" ? "phone-56-pair" : size;

/** Geometries whose width follows the label, so the loading look pins them to the box they had. */
const AUTO_WIDTH: ReadonlySet<Geometry> = new Set([
  "admin-40",
  "admin-36",
  "admin-34",
  "phone-44",
  "phone-56-pair",
]);
/** Geometries where the ring replaces the label (the label stays for screen readers). The others show the ring before it. */
const RING_REPLACES_LABEL: ReadonlySet<Geometry> = new Set([
  "admin-36",
  "admin-34",
  "phone-44",
  "phone-56-pair",
]);

const ICON_PX: Record<Geometry, number> = {
  "admin-40": 16,
  "admin-36": 16,
  "admin-34": 16,
  "phone-56": 20,
  // entrepreneur/MyLink draws the copy icon at 18 in the pair secondary.
  "phone-56-pair": 18,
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
  /**
   * Announces as disabled (`aria-disabled`) and ignores clicks, but keeps its ready look. For a page whose approved board draws the
   * button ready while it cannot act yet (an empty reply box); once the board is redrawn the page switches to `disabled`.
   * Ignored while `disabled` is set.
   */
  softDisabled?: boolean;
  /** Fills the width of its container. The phone CTA sizes always do. */
  fullWidth?: boolean;
  /** Gets the raw click. When `href` is set, call `preventDefault()` only if `isPlainLeftClick(event)`, so Cmd-click and Ctrl-click still open a new tab. */
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Renders a link (`<a>`) that looks like the button. Dropped while disabled, so the link cannot be followed. */
  href?: string;
  /**
   * With `href`: opens the link in a new tab and keeps the new page from reaching this one (`target="_blank"` and
   * `rel="noopener noreferrer"`), for a page that is not ours, such as the owner's new website. Ignored without `href`.
   */
  newTab?: boolean;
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
  softDisabled = false,
  fullWidth = false,
  onClick,
  href,
  newTab = false,
  type = "button",
  previewState,
  children,
}: ButtonProps) {
  const { ref, pinned } = useLoadingBox<HTMLButtonElement & HTMLAnchorElement>(
    loading,
  );
  const soft = softDisabled && !disabled;
  const blocked = disabled || soft || loading;
  const geometry = geometryOf(size, variant);
  const hideLabel = loading && RING_REPLACES_LABEL.has(geometry);
  const pin =
    pinned && AUTO_WIDTH.has(geometry)
      ? { width: pinned.width, height: pinned.height }
      : undefined;

  const common = {
    ref,
    className: "ss-button",
    "data-size": size,
    "data-variant": variant,
    "data-loading": loading ? "true" : undefined,
    "data-full-width": fullWidth ? "true" : undefined,
    "data-preview": previewState,
    "aria-busy": loading ? true : undefined,
    "aria-disabled": disabled || soft ? true : undefined,
    "data-soft-disabled": soft ? "true" : undefined,
    style: pin,
    onClick: (event: MouseEvent<HTMLElement>) => {
      if (swallowClick(event, blocked)) return;
      onClick?.(event);
    },
  };

  const content = (
    <>
      {loading ? (
        <Spinner />
      ) : icon ? (
        <Icon name={icon} size={ICON_PX[geometry]} />
      ) : null}
      <span
        className={
          hideLabel
            ? "ss-button__label ss-button__label--hidden"
            : "ss-button__label"
        }
      >
        {children}
      </span>
    </>
  );

  if (href !== undefined) {
    return (
      <a
        {...common}
        {...linkProps({ href, disabled, blocked, onClick })}
        {...(newTab && !disabled
          ? { target: "_blank", rel: "noopener noreferrer" }
          : {})}
      >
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
