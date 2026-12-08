import { t } from "@signal-story/i18n";
import type { MouseEvent, ReactNode } from "react";
import { linkProps, navigateClick } from "../buttons/link.ts";
import type { PreviewState } from "../buttons/state.ts";
import { Icon, type IconName } from "../icons/Icon.tsx";

export type TabBarItemProps = {
  icon: IconName;
  href: string;
  /** This link is the page on screen: `aria-current="page"`, bold ink label and the 32 x 3 accent bar. */
  current?: boolean;
  /** Looks disabled and cannot be followed (no `href`, `aria-disabled`). */
  disabled?: boolean;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  children: ReactNode;
};

/** One item of the phone tab bar (phone.tab-bar-item): a 24 px icon over a 12 px label, 64 high. */
export function TabBarItem({ icon, href, current = false, disabled = false, onClick, previewState, children }: TabBarItemProps) {
  return (
    <a
      className="ss-tab-bar-item"
      data-preview={previewState}
      aria-current={current && !disabled ? "page" : undefined}
      {...linkProps({ href, disabled, onClick })}
    >
      <Icon name={icon} size={24} />
      {children}
    </a>
  );
}

export type TabBarLink = { id: string; label: string; icon: IconName; href: string; disabled?: boolean };

export type TabBarProps = {
  /** Four items on the boards. */
  items: readonly TabBarLink[];
  /** The `id` of the page on screen. */
  active: string;
  /** The landmark name. Default "Main". */
  label?: string;
  /** Called for a plain left click on a link; a Cmd, Ctrl or Shift click is left to the browser (a new tab). Call `preventDefault()` here to navigate without a page load. */
  onNavigate?: (id: string, event: MouseEvent<HTMLElement>) => void;
};

/** The bar pinned under a phone screen: equal items on a hairline. A `nav` landmark of links, the open one `aria-current="page"`. */
export function TabBar({ items, active, label = t("shells.tabBar.label"), onNavigate }: TabBarProps) {
  return (
    <nav className="ss-tab-bar" aria-label={label}>
      <ul className="ss-tab-bar__list">
        {items.map((item) => (
          <li key={item.id} className="ss-tab-bar__cell">
            <TabBarItem
              icon={item.icon}
              href={item.href}
              current={item.id === active}
              disabled={item.disabled}
              onClick={navigateClick(item.id, onNavigate)}
            >
              {item.label}
            </TabBarItem>
          </li>
        ))}
      </ul>
    </nav>
  );
}
