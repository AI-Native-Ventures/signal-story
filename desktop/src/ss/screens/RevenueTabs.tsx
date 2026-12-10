import { t } from "@signal-story/i18n";
import { UnderlineTabs } from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";

// The strip under the Revenue title: Overview, Leaving, Credits and refunds. The three Revenue screens draw it the same way. The
// board sits it 8 closer to the title than the page gap.

export type RevenueTab = "overview" | "leaving" | "credits";

const STRIP: CSSProperties = { marginTop: -8 };

const HREF: Record<RevenueTab, string> = {
  overview: "#revenue",
  leaving: "#revenue/leaving",
  credits: "#revenue/credits",
};

export type RevenueTabsProps = {
  active: RevenueTab;
  /** A plain left click on a tab; a Cmd, Ctrl or Shift click opens the link in a new tab. */
  onNavigate?: (tab: RevenueTab, event: MouseEvent<HTMLElement>) => void;
};

export function RevenueTabs({ active, onNavigate }: RevenueTabsProps) {
  return (
    <div style={STRIP}>
      <UnderlineTabs
        label={t("p4.revenue.tabs.label")}
        active={active}
        items={(["overview", "leaving", "credits"] as const).map((id) => ({
          id,
          label: t(`p4.revenue.tabs.${id}`),
          href: HREF[id],
        }))}
        onNavigate={(id, event) => onNavigate?.(id as RevenueTab, event)}
      />
    </div>
  );
}
