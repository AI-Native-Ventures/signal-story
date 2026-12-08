import type { MouseEvent, ReactNode } from "react";
import { type PreviewState, swallowClick } from "../buttons/state.ts";

export type SubNavItemProps = {
  href: string;
  /** This link is the page on screen: `aria-current="page"` and the ink fill. */
  current?: boolean;
  /** Looks disabled and cannot be followed (no `href`, `aria-disabled`). */
  disabled?: boolean;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  children: ReactNode;
};

/** One row of the Settings side list (admin.subnav-item): text only, 40 high. */
export function SubNavItem({ href, current = false, disabled = false, onClick, previewState, children }: SubNavItemProps) {
  return (
    <a
      className="ss-sub-nav-item"
      data-preview={previewState}
      href={disabled ? undefined : href}
      aria-current={current && !disabled ? "page" : undefined}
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

export type SubNavLink = { id: string; label: string; href: string; disabled?: boolean };

export type SubNavProps = {
  /** What the list navigates ("Settings"). Read by screen readers as the landmark name. */
  label: string;
  items: readonly SubNavLink[];
  /** The `id` of the page on screen. */
  active: string;
  onNavigate?: (id: string, event: MouseEvent<HTMLElement>) => void;
};

/** The vertical list at the left of the Settings pages: a `nav` landmark holding a list of links. 220 wide as a page column. */
export function SubNav({ label, items, active, onNavigate }: SubNavProps) {
  return (
    <nav className="ss-sub-nav" aria-label={label}>
      <ul className="ss-sub-nav__list">
        {items.map((item) => (
          <li key={item.id}>
            <SubNavItem
              href={item.href}
              current={item.id === active}
              disabled={item.disabled}
              onClick={(event) => onNavigate?.(item.id, event)}
            >
              {item.label}
            </SubNavItem>
          </li>
        ))}
      </ul>
    </nav>
  );
}
