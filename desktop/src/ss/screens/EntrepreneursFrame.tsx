import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  PageTitle,
  type TabLink,
  UnderlineTabs,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";

// The page every Entrepreneurs board shares (Trial calls, Commission, Payouts, and the screens beside them): the admin nav with
// Entrepreneurs current, the page title with its actions at the right, and the row of six underline tabs. Library parts only.
// The open tab comes from `active` alone. Hrefs are in-page placeholders until the routes are wired.

export type EntrepreneursTab =
  | "people"
  | "applications"
  | "trial"
  | "commission"
  | "payouts"
  | "support";

const TABS: readonly EntrepreneursTab[] = [
  "people",
  "applications",
  "trial",
  "commission",
  "payouts",
  "support",
];

/** The six labels in board order. */
export function entrepreneursTabLabels(): string[] {
  return TABS.map((id) => t(`entrepreneursFrame.tabs.${id}`));
}

const HEADER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const TITLE: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
// The boards draw the tab row 8 closer to the title than the page's 20 gap.
const PULL_UP: CSSProperties = { marginTop: "calc(-1 * var(--ss-space-8))" };

export type EntrepreneursFrameProps = {
  /** The tab on screen. */
  active: EntrepreneursTab;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** The buttons at the right of the title (Payouts has Export and Approve). */
  actions?: ReactNode;
  /** A plain left click on a tab. A Cmd, Ctrl or Shift click is left to the browser. */
  onNavigate?: (id: EntrepreneursTab, event: MouseEvent<HTMLElement>) => void;
  /** The page's own blocks, after the tab row. */
  children: ReactNode;
};

/** The nav, title, actions and tab row of every Entrepreneurs screen. */
export function EntrepreneursFrame({
  active,
  needsCount,
  actions,
  onNavigate,
  children,
}: EntrepreneursFrameProps) {
  const items: TabLink[] = TABS.map((id) => ({
    id,
    label: t(`entrepreneursFrame.tabs.${id}`),
    href: `#entrepreneurs/${id}`,
  }));
  return (
    <AdminShell
      nav={
        <AdminNav
          active="entrepreneurs"
          counts={needsCount ? { needs: needsCount } : undefined}
        />
      }
    >
      <div style={HEADER}>
        <div style={TITLE}>
          <PageTitle surface="admin">{t("entrepreneursFrame.title")}</PageTitle>
        </div>
        {actions ? <div style={ACTIONS}>{actions}</div> : null}
      </div>
      <div style={PULL_UP}>
        <UnderlineTabs
          label={t("entrepreneursFrame.tabs.label")}
          items={items}
          active={active}
          onNavigate={(id, event) =>
            onNavigate?.(id as EntrepreneursTab, event)
          }
        />
      </div>
      {children}
    </AdminShell>
  );
}
