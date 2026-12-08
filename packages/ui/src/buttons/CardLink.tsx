import type { MouseEvent, ReactNode } from "react";
import { type PreviewState, swallowClick } from "./state.ts";

export type CardLinkProps = {
  href: string;
  /** admin: 12 padding, 12 radius, 1px hairline. phone: 14 16 padding, 16 radius, 1.5px hairline. */
  surface: "admin" | "phone";
  /** The open item in a list: accent tint and accent border. Sets `aria-current="true"`. */
  selected?: boolean;
  /** Looks disabled and cannot be followed (no `href`, `aria-disabled`). */
  disabled?: boolean;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  children: ReactNode;
};

/** A whole card that is one link (admin.card-link, phone.card-link). */
export function CardLink({
  href,
  surface,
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
      data-selected={selected ? "true" : undefined}
      data-preview={previewState}
      href={disabled ? undefined : href}
      aria-current={selected ? true : undefined}
      aria-disabled={disabled ? true : undefined}
      onClick={(event) => {
        if (swallowClick(event, disabled)) return;
        onClick?.(event);
      }}
    >
      {children}
    </a>
  );
}
