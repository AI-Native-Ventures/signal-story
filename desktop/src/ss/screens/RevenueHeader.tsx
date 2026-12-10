import { t } from "@signal-story/i18n";
import { DropdownTrigger, PageTitle } from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { GuardedButton } from "./GuardedButton.tsx";
import { RevenueTabs, type RevenueTab } from "./RevenueTabs.tsx";

// What the three Revenue screens (Overview, Leaving, Credits and refunds) draw first, the same way each time: the title, the
// cycle button, Export, and the tab strip. Two blocks of the page's flow, so the page's 20 gap runs between them.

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
  gap: "var(--ss-space-10)",
};

export type RevenueHeaderProps = {
  active: RevenueTab;
  /** The cycle on screen: "26 Nov to 25 Dec". */
  period: string;
  /** The cycle button was pressed: the parent shows its picker and updates `period`. */
  onChoosePeriod?: () => void;
  /** "Export". Async: the button shows its ring until it settles. */
  onExport?: () => Promise<void> | void;
  /** A Revenue tab was chosen (plain left click). */
  onTab?: (tab: RevenueTab, event: MouseEvent<HTMLElement>) => void;
};

export function RevenueHeader({
  active,
  period,
  onChoosePeriod,
  onExport,
  onTab,
}: RevenueHeaderProps) {
  return (
    <>
      <div style={HEADER}>
        <PageTitle surface="admin">{t("p4.revenue.title")}</PageTitle>
        <div style={ACTIONS}>
          <DropdownTrigger
            label={t("p4.revenue.periodLabel", { period })}
            onClick={() => onChoosePeriod?.()}
          >
            {period}
          </DropdownTrigger>
          <GuardedButton
            label={t("p4.revenue.export")}
            logLabel="Export"
            failedText={t("p4.revenue.exportFailed")}
            onRun={onExport}
          />
        </div>
      </div>
      <RevenueTabs active={active} onNavigate={onTab} />
    </>
  );
}
