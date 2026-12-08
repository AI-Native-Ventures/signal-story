import { t } from "@signal-story/i18n";
import { type MouseEvent, type ReactNode, useId } from "react";
import type { IconName } from "../icons/Icon.tsx";
import { Brand } from "./Brand.tsx";
import { NavItem } from "./NavItem.tsx";

export type AdminNavId =
  | "home"
  | "channels"
  | "pipeline"
  | "needs"
  | "leads"
  | "outreach"
  | "previews"
  | "clients"
  | "requests"
  | "setup"
  | "posts"
  | "revenue"
  | "entrepreneurs"
  | "agents"
  | "settings";

type Group = {
  /** Key under `shells.adminNav.groups`; the first group has no heading. */
  heading: "gettingClients" | "keepingClients" | "runningIt" | null;
  items: ReadonlyArray<{ id: AdminNavId; icon: IconName }>;
};

/** The 15 destinations in 4 groups, in the order every admin board draws them. */
const GROUPS: readonly Group[] = [
  {
    heading: null,
    items: [
      { id: "home", icon: "home" },
      { id: "channels", icon: "hash" },
      { id: "pipeline", icon: "funnel" },
      { id: "needs", icon: "alert-triangle" },
    ],
  },
  {
    heading: "gettingClients",
    items: [
      { id: "leads", icon: "search" },
      { id: "outreach", icon: "send" },
      { id: "previews", icon: "eye" },
    ],
  },
  {
    heading: "keepingClients",
    items: [
      { id: "clients", icon: "users" },
      { id: "requests", icon: "inbox" },
      { id: "setup", icon: "globe" },
      { id: "posts", icon: "grid" },
      { id: "revenue", icon: "card" },
    ],
  },
  {
    heading: "runningIt",
    items: [
      { id: "entrepreneurs", icon: "phone" },
      { id: "agents", icon: "robot" },
      { id: "settings", icon: "settings" },
    ],
  },
];

export type AdminNavProps = {
  /** The destination of the page on screen. Exactly one item is current. */
  active: AdminNavId;
  /** Content for the right end of a row, by destination (the "Needs a person" count). The nav draws no badge look itself. */
  badges?: Partial<Record<AdminNavId, ReactNode>>;
  /** Destinations that look disabled and cannot be followed. */
  disabled?: readonly AdminNavId[];
  /** Where a destination goes. Default `#<id>`. */
  href?: (id: AdminNavId) => string;
  /** Called when a destination is picked (click, Enter). Call `event.preventDefault()` to route client side. */
  onNavigate?: (id: AdminNavId, event: MouseEvent<HTMLElement>) => void;
};

/**
 * The left rail of the admin portal: brand, then 15 links in 4 groups. A `nav` landmark named "Admin"; the current page
 * is marked with `aria-current="page"`. Each group is a list, and the three headed groups are named by their heading.
 */
export function AdminNav({ active, badges, disabled = [], href = (id) => `#${id}`, onNavigate }: AdminNavProps) {
  const prefix = useId();
  return (
    <nav className="ss-admin-nav" aria-label={t("shells.adminNav.label")}>
      <div className="ss-admin-nav__brand">
        <Brand />
      </div>
      {GROUPS.map((group) => {
        const list = (
          <ul className="ss-admin-nav__list" aria-labelledby={group.heading ? `${prefix}-${group.heading}` : undefined}>
            {group.items.map((item) => (
              <li key={item.id}>
                <NavItem
                  icon={item.icon}
                  href={href(item.id)}
                  current={item.id === active}
                  disabled={disabled.includes(item.id)}
                  badge={badges?.[item.id]}
                  onClick={(event) => onNavigate?.(item.id, event)}
                >
                  {t(`shells.adminNav.items.${item.id}`)}
                </NavItem>
              </li>
            ))}
          </ul>
        );
        if (!group.heading) return <div key="first" className="ss-admin-nav__group">{list}</div>;
        return (
          <div key={group.heading} className="ss-admin-nav__group">
            <span id={`${prefix}-${group.heading}`} className="ss-admin-nav__heading">
              {t(`shells.adminNav.groups.${group.heading}`)}
            </span>
            {list}
          </div>
        );
      })}
    </nav>
  );
}
