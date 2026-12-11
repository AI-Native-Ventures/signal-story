import { t } from "@signal-story/i18n";
import { createContext, type MouseEvent, type ReactNode, useContext, useId } from "react";
import { navigateClick } from "../buttons/link.ts";
import type { IconName } from "../icons/Icon.tsx";
import { Count } from "../status/Count.tsx";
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
  /**
   * The number at the right end of a row, by destination (the red "Needs a person" count). Zero or missing draws nothing.
   * The link is named "<label>, <number>" so a screen reader does not run the two together.
   */
  counts?: Partial<Record<AdminNavId, number>>;
  /** Destinations that look disabled and cannot be followed. */
  disabled?: readonly AdminNavId[];
  /** Where a destination goes. Default `#<id>`. */
  href?: (id: AdminNavId) => string;
  /** Called for a plain left click on a link; a Cmd, Ctrl or Shift click is left to the browser (a new tab). Call `preventDefault()` here to navigate without a page load. */
  onNavigate?: (id: AdminNavId, event: MouseEvent<HTMLElement>) => void;
};

/** What the app around a screen decides for the nav the screen draws: where the links go and which are off. */
export type AdminNavRouting = Pick<AdminNavProps, "counts" | "disabled" | "href" | "onNavigate">;

const RoutingContext = createContext<AdminNavRouting>({});

/**
 * Gives every `AdminNav` below it the app's routing: the screens draw the whole board, nav included, and know nothing
 * about the router, so the app shell supplies the links once here. A prop on an `AdminNav` still wins over this.
 */
export function AdminNavRoutingProvider({ value, children }: { value: AdminNavRouting; children: ReactNode }) {
  return <RoutingContext.Provider value={value}>{children}</RoutingContext.Provider>;
}

/**
 * The left rail of the admin portal: brand, then 15 links in 4 groups. A `nav` landmark named "Admin"; the current page
 * is marked with `aria-current="page"`. Each group is a list, and the three headed groups are named by their heading.
 */
export function AdminNav(props: AdminNavProps) {
  const routing = useContext(RoutingContext);
  const active = props.active;
  const counts = props.counts ?? routing.counts;
  const disabled = props.disabled ?? routing.disabled ?? [];
  const href = props.href ?? routing.href ?? ((id: AdminNavId) => `#${id}`);
  const onNavigate = props.onNavigate ?? routing.onNavigate;
  const prefix = useId();
  const countOf = (id: AdminNavId) => {
    const value = counts?.[id];
    return value !== undefined && value > 0 ? value : undefined;
  };
  return (
    <nav className="ss-admin-nav" aria-label={t("shells.adminNav.label")}>
      <div className="ss-admin-nav__brand">
        <Brand />
      </div>
      {GROUPS.map((group) => {
        const list = (
          <ul className="ss-admin-nav__list" aria-labelledby={group.heading ? `${prefix}-${group.heading}` : undefined}>
            {group.items.map((item) => {
              const label = t(`shells.adminNav.items.${item.id}`);
              const count = countOf(item.id);
              return (
                <li key={item.id}>
                  <NavItem
                    icon={item.icon}
                    href={href(item.id)}
                    current={item.id === active}
                    disabled={disabled.includes(item.id)}
                    badge={count !== undefined ? <Count value={count} /> : undefined}
                    ariaLabel={count !== undefined ? t("shells.adminNav.withCount", { label, count }) : undefined}
                    onClick={navigateClick(item.id, onNavigate)}
                  >
                    {label}
                  </NavItem>
                </li>
              );
            })}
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
