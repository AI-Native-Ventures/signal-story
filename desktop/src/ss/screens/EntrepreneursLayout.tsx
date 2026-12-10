import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  PageTitle,
  type TabLink,
  UnderlineTabs,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";

// The frame every Entrepreneurs page shares: the admin shell with "Entrepreneurs" current in the nav, the page title with a
// slot for that page's header actions at its right, and the six tabs (People, Applications, Trial calls, Commission,
// Payouts, Support). The page's own blocks follow as children, so the page's 20 gap runs through them. The month line
// ("December 2026") belongs to the People page's header actions, so a page without one (Support) draws none.

/** The six pages, in board order. */
export type EntrepreneursTab =
  | "people"
  | "applications"
  | "trial"
  | "commission"
  | "payouts"
  | "support";

export const ENTREPRENEURS_TABS: readonly EntrepreneursTab[] = [
  "people",
  "applications",
  "trial",
  "commission",
  "payouts",
  "support",
];

const HEADER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-start",
  gap: "var(--ss-space-10)",
};
// The board draws the tab row 8 closer to the title than the page gap.
const TABS: CSSProperties = { marginTop: -8 };

export type EntrepreneursLayoutProps = {
  /** The page on screen. */
  active: EntrepreneursTab;
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  /** The page's header actions, drawn at the right of the title. */
  actions?: ReactNode;
  /** A plain left click on a tab. Call `preventDefault()` to navigate without a page load. */
  onTab?: (tab: EntrepreneursTab, event: MouseEvent<HTMLElement>) => void;
  children?: ReactNode;
};

/** Where a tab goes: People is the Entrepreneurs index, the other five are below it. In-page hrefs until the routes are wired. */
export function entrepreneursTabHref(tab: EntrepreneursTab): string {
  return tab === "people" ? "#entrepreneurs" : `#entrepreneurs/${tab}`;
}

function tabItems(): TabLink[] {
  return ENTREPRENEURS_TABS.map((id) => ({
    id,
    label: t(`p5.entrepreneurs.tabs.${id}`),
    href: entrepreneursTabHref(id),
  }));
}

/** The six tab labels in board order. */
export function entrepreneursTabLabels(): string[] {
  return tabItems().map((tab) => tab.label);
}

/** The admin shell, the Entrepreneurs title with its actions, the six tabs, then the page's blocks. */
export function EntrepreneursLayout({
  active,
  needsCount,
  actions,
  onTab,
  children,
}: EntrepreneursLayoutProps) {
  return (
    <AdminShell
      nav={<AdminNav active="entrepreneurs" counts={{ needs: needsCount }} />}
    >
      <div style={HEADER}>
        <PageTitle surface="admin">{t("p5.entrepreneurs.title")}</PageTitle>
        {actions === undefined ? null : <div style={ACTIONS}>{actions}</div>}
      </div>
      <div style={TABS}>
        <UnderlineTabs
          label={t("p5.entrepreneurs.tabs.label")}
          items={tabItems()}
          active={active}
          onNavigate={(id, event) => onTab?.(id as EntrepreneursTab, event)}
        />
      </div>
      {children}
    </AdminShell>
  );
}
