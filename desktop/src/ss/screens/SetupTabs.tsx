import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  PageTitle,
  UnderlineTabs,
} from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";

// The frame the three Setup screens share (Going live, Add-ons, Client accounts): the nav with Setup open, the page title and
// the tab strip. Each screen puts its figures and table inside.

export type SetupTabId = "goingLive" | "addOns" | "accounts";

const TAB_IDS: readonly SetupTabId[] = ["goingLive", "addOns", "accounts"];

const HREF: Record<SetupTabId, string> = {
  goingLive: "#setup",
  addOns: "#setup/add-ons",
  accounts: "#setup/accounts",
};

// The board draws the tab row 8 closer to the title than the page gap.
const TABS: CSSProperties = { marginTop: -8 };

export type SetupTabsProps = {
  active: SetupTabId;
  /** A tab other than the open one was pressed. */
  onTab?: (tab: SetupTabId) => void;
};

/** The strip of the three Setup tabs. */
export function SetupTabs({ active, onTab }: SetupTabsProps) {
  return (
    <div style={TABS}>
      <UnderlineTabs
        label={t("setup.tabs.label")}
        active={active}
        items={TAB_IDS.map((id) => ({
          id,
          label: t(`setup.tabs.${id}`),
          href: HREF[id],
        }))}
        onNavigate={(id, event) => {
          if (!onTab) return;
          event.preventDefault();
          if (id !== active) onTab(id as SetupTabId);
        }}
      />
    </div>
  );
}

export type SetupFrameProps = SetupTabsProps & {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  children: ReactNode;
};

/** The nav, the "Setup" title and the tab strip, then the screen's own blocks. */
export function SetupFrame({
  needsCount,
  active,
  onTab,
  children,
}: SetupFrameProps) {
  return (
    <AdminShell
      nav={<AdminNav active="setup" counts={{ needs: needsCount }} />}
    >
      <PageTitle surface="admin">{t("setup.title")}</PageTitle>
      <SetupTabs active={active} onTab={onTab} />
      {children}
    </AdminShell>
  );
}
