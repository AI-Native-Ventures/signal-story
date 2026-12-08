import type { MouseEvent, ReactNode } from "react";
import { type PreviewState, swallowClick } from "../buttons/state.ts";
import { Icon, type IconName } from "../icons/Icon.tsx";

export type NavItemProps = {
  icon: IconName;
  href: string;
  /** This link is the page on screen: `aria-current="page"` and the peach look. */
  current?: boolean;
  /** Looks disabled and cannot be followed (no `href`, `aria-disabled`). */
  disabled?: boolean;
  /**
   * Drawn at the right end of the row, for example a `Count`. The look of what goes here belongs to the status family:
   * the row only gives it a slot and pushes it to the edge.
   */
  badge?: ReactNode;
  /** The link's name when the row's words alone read badly, for example "Needs a person, 5". Must contain the visible label. */
  ariaLabel?: string;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  children: ReactNode;
};

/** One row of the admin nav (admin.nav-item): a 20 px icon and a label, 44 high. */
export function NavItem({
  icon,
  href,
  current = false,
  disabled = false,
  badge,
  ariaLabel,
  onClick,
  previewState,
  children,
}: NavItemProps) {
  return (
    <a
      className="ss-nav-item"
      aria-label={ariaLabel}
      data-preview={previewState}
      href={disabled ? undefined : href}
      aria-current={current && !disabled ? "page" : undefined}
      aria-disabled={disabled ? true : undefined}
      onClick={(event) => {
        if (swallowClick(event, disabled)) return;
        onClick?.(event);
      }}
    >
      <Icon name={icon} size={20} />
      <span className="ss-nav-item__label">{children}</span>
      {badge ? <span className="ss-nav-item__slot">{badge}</span> : null}
    </a>
  );
}
