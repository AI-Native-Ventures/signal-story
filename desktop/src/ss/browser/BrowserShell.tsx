import { t } from "@signal-story/i18n";
import { AdminNav, AdminShell, PageTitle } from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";
import { AgentsSubNav } from "../agents/AgentsSubNav.tsx";
import type { BrowserChromeVm } from "./BrowserShell.vm.ts";
import { type BrowserTabId, BrowserTabs } from "./BrowserTabs.tsx";

// The frame of every Browser page: the admin nav, the "Agents" title with the page's own buttons at the right, the row of
// Agents pages with Browser open, and the row of Browser pages with `active` open. The page's blocks follow as siblings,
// so the page's 20 gap runs through them. Library parts only; everything shown comes from props.

const HEAD: CSSProperties = {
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

export type BrowserShellProps = BrowserChromeVm & {
  /** The Browser page on screen. */
  active: BrowserTabId;
  /** The buttons at the right of the title. */
  actions?: ReactNode;
  children: ReactNode;
};

export function BrowserShell({
  needsCount,
  tabs,
  active,
  actions,
  children,
}: BrowserShellProps) {
  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: needsCount }} />}
    >
      <div style={HEAD}>
        <div style={TITLE}>
          <PageTitle surface="admin">{t("p6.browserShell.title")}</PageTitle>
        </div>
        <div style={ACTIONS}>{actions}</div>
      </div>
      <AgentsSubNav active="browser" />
      <BrowserTabs active={active} counts={tabs} />
      {children}
    </AdminShell>
  );
}
