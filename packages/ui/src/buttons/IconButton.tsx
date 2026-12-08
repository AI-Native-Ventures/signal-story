import type { MouseEvent } from "react";
import { Icon, type IconName } from "../icons/Icon.tsx";
import { tokens } from "../tokens/tokens.ts";
import { Spinner } from "./Spinner.tsx";
import { linkProps } from "./link.ts";
import { type PreviewState, swallowClick } from "./state.ts";

/**
 * The icon button looks on the approved boards (component-states.json). The number is the drawn box.
 * small: admin 30 hairline tile. round-dark: admin 44 ink circle. plain: phone 44 hit area, no fill until hover.
 * accent: 48 accent circle (send). filled: 44 white tile with an ink border. record: 112 accent circle.
 */
export type IconButtonSize = "small" | "round-dark" | "plain" | "accent" | "filled" | "record";

const ICON: Record<IconButtonSize, { px: number; stroke?: number }> = {
  small: { px: tokens.icon.size[16], stroke: tokens.icon.strokeWidth.heavy },
  "round-dark": { px: tokens.icon.size[18] },
  plain: { px: tokens.icon.size[22] },
  accent: { px: tokens.icon.size[22] },
  filled: { px: tokens.icon.size[20] },
  record: { px: tokens.icon.size[44] },
};

export type IconButtonProps = {
  icon: IconName;
  /** The accessible name. An icon button has no visible text, so this is required. */
  label: string;
  size: IconButtonSize;
  /** Replaces the icon with the ring, sets `aria-busy="true"` and ignores clicks. The box does not change. */
  loading?: boolean;
  /** Looks disabled and ignores clicks. Stays focusable (`aria-disabled`). */
  disabled?: boolean;
  /** Gets the raw click. When `href` is set, call `preventDefault()` only if `isPlainLeftClick(event)`, so Cmd-click and Ctrl-click still open a new tab. */
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Renders a link (`<a>`) with the same look, for example the back arrow. Dropped while disabled. */
  href?: string;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
};

export function IconButton({
  icon,
  label,
  size,
  loading = false,
  disabled = false,
  onClick,
  href,
  previewState,
}: IconButtonProps) {
  const blocked = disabled || loading;
  const common = {
    className: "ss-icon-button",
    "data-size": size,
    "data-preview": previewState,
    "aria-label": label,
    "aria-busy": loading ? true : undefined,
    "aria-disabled": disabled ? true : undefined,
    onClick: (event: MouseEvent<HTMLElement>) => {
      if (swallowClick(event, blocked)) return;
      onClick?.(event);
    },
  };
  const { px, stroke } = ICON[size];
  const content = loading ? (
    <Spinner size={size === "record" ? "large" : "default"} />
  ) : (
    <Icon name={icon} size={px} strokeWidth={stroke} />
  );

  if (href !== undefined) {
    return (
      <a {...common} {...linkProps({ href, disabled, blocked, onClick })}>
        {content}
      </a>
    );
  }
  return (
    <button {...common} type="button">
      {content}
    </button>
  );
}
