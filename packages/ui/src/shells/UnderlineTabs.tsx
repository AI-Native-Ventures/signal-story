import type { MouseEvent, ReactNode } from "react";
import { linkProps, navigateClick } from "../buttons/link.ts";
import type { PreviewState } from "../buttons/state.ts";

export type TabProps = {
  href: string;
  /** This link is the page on screen: `aria-current="page"` and the accent underline. */
  current?: boolean;
  /** Looks disabled and cannot be followed (no `href`, `aria-disabled`). */
  disabled?: boolean;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  children: ReactNode;
};

/** One underline tab (admin.tab), 44 high with a 3 px underline. */
export function Tab({ href, current = false, disabled = false, onClick, previewState, children }: TabProps) {
  return (
    <a
      className="ss-tab"
      data-preview={previewState}
      aria-current={current && !disabled ? "page" : undefined}
      {...linkProps({ href, disabled, onClick })}
    >
      {children}
    </a>
  );
}

export type TabLink = { id: string; label: string; href: string; disabled?: boolean };

export type UnderlineTabsProps = {
  /** What the row switches between ("Agent pages"). Read by screen readers as the landmark name. */
  label: string;
  items: readonly TabLink[];
  /** The `id` of the page on screen. */
  active: string;
  /** Called for a plain left click on a link; a Cmd, Ctrl or Shift click is left to the browser (a new tab). Call `preventDefault()` here to navigate without a page load. */
  onNavigate?: (id: string, event: MouseEvent<HTMLElement>) => void;
};

/**
 * The row of tabs under a page title. Every tab on the boards goes to its own page, so this is a `nav` landmark of links
 * with `aria-current="page"` on the open one, not the tabs widget (which is for panels on one page, and would need roving
 * focus and arrow keys). Tab moves through the links in reading order.
 */
export function UnderlineTabs({ label, items, active, onNavigate }: UnderlineTabsProps) {
  return (
    <nav className="ss-underline-tabs" aria-label={label}>
      <ul className="ss-underline-tabs__list">
        {items.map((item) => (
          <li key={item.id}>
            <Tab
              href={item.href}
              current={item.id === active}
              disabled={item.disabled}
              onClick={navigateClick(item.id, onNavigate)}
            >
              {item.label}
            </Tab>
          </li>
        ))}
      </ul>
    </nav>
  );
}
