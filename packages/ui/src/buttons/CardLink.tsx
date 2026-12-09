import type { MouseEvent, ReactNode } from "react";
import { linkProps } from "./link.ts";
import type { PreviewState } from "./state.ts";

export type CardLinkProps = {
  href: string;
  /** admin: 12 padding, 12 radius, 1px hairline. phone: 14 16 padding, 16 radius, 1.5px hairline. */
  surface: "admin" | "phone";
  /**
   * A photo card (admin only): no padding and a 14 radius, so a picture can run to the edges, and the card is the
   * positioning box for a badge laid over the picture. `MediaCard` uses it.
   */
  media?: boolean;
  /** The open item in a list: accent tint and accent border. Sets `aria-current="true"`. */
  selected?: boolean;
  /** Looks disabled and cannot be followed (no `href`, `aria-disabled`). */
  disabled?: boolean;
  /** Gets the raw click. Call `preventDefault()` only when `isPlainLeftClick(event)`, so Cmd-click and Ctrl-click still open a new tab. */
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  children: ReactNode;
};

/** A whole card that is one link (admin.card-link, phone.card-link). */
export function CardLink({
  href,
  surface,
  media = false,
  selected = false,
  disabled = false,
  onClick,
  previewState,
  children,
}: CardLinkProps) {
  return (
    <a
      className="ss-card-link"
      data-surface={surface}
      data-media={media ? "true" : undefined}
      data-selected={selected ? "true" : undefined}
      data-preview={previewState}
      aria-current={selected ? true : undefined}
      {...linkProps({ href, disabled, onClick })}
    >
      {children}
    </a>
  );
}
