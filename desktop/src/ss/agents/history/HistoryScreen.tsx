import { t } from "@signal-story/i18n";
import { AdminNav, AdminShell, Card, Table } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { rand } from "../../screens/pipelineFormat.ts";
import { AgentFrame, type AgentFrameTab } from "../AgentFrame.tsx";
import { ChangesList } from "../rules/ChangesList.tsx";
import type { HistoryVm } from "./HistoryScreen.vm.ts";

// admin/AgentHistory: one agent's History tab. The header and tab strip are AgentFrame; below it a table of its weeks and the list
// of changes made to its instructions. Both read the model; nothing here keeps state.

const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const MAIN_COLUMN: CSSProperties = {
  flex: "3 1 480px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const SIDE_COLUMN: CSSProperties = {
  flex: "2 1 300px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};

export type HistoryScreenProps = {
  vm: HistoryVm;
  /** The On switch was used; `on` is the value it asks for. The switch moves only when `vm.agent.on` changes. */
  onToggleOn?: (on: boolean) => void;
  /** Pause was pressed. */
  onPause?: () => void;
  /** "Talk to <agent>" was pressed. */
  onTalk?: () => void;
  /** A tab other than History or Talk was pressed. */
  onTab?: (tab: AgentFrameTab) => void;
};

/** One agent's History tab. */
export function HistoryScreen({
  vm,
  onToggleOn,
  onPause,
  onTalk,
  onTab,
}: HistoryScreenProps) {
  const navigate = (tab: AgentFrameTab) => {
    if (tab === "talk") onTalk?.();
    else if (tab !== "history") onTab?.(tab);
  };
  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
      <AgentFrame
        agent={vm.agent}
        tab="history"
        onToggle={onToggleOn}
        onPause={onPause}
        onNavigate={navigate}
      >
        <div style={COLUMNS}>
          <div style={MAIN_COLUMN}>
            <Card title={t("p6.agentHistory.weeks.title")}>
              <Table
                label={t("p6.agentHistory.weeks.title")}
                columns={[
                  {
                    key: "week",
                    header: t("p6.agentHistory.weeks.weekOf"),
                    rowHeader: true,
                  },
                  {
                    key: "jobs",
                    header: t("p6.agentHistory.weeks.jobs"),
                    align: "right",
                  },
                  {
                    key: "without",
                    header: t("p6.agentHistory.weeks.without"),
                    align: "right",
                  },
                  {
                    key: "held",
                    header: t("p6.agentHistory.weeks.held"),
                    align: "right",
                  },
                  {
                    key: "paid",
                    header: t("p6.agentHistory.weeks.paid"),
                    align: "right",
                  },
                  {
                    key: "cost",
                    header: t("p6.agentHistory.weeks.cost"),
                    align: "right",
                  },
                ]}
                rows={vm.weeks.map((week) => ({
                  id: week.weekOf,
                  cells: {
                    week: week.weekOf,
                    jobs: week.jobs,
                    without: `${week.withoutPersonPercent}%`,
                    held: week.heldBack,
                    paid: `${week.paidPercent}%`,
                    cost: rand(week.costCents / 100),
                  },
                }))}
              />
            </Card>
          </div>
          <div style={SIDE_COLUMN}>
            <ChangesList
              title={t("p6.agentHistory.changes.title")}
              changes={vm.changes}
            />
          </div>
        </div>
      </AgentFrame>
    </AdminShell>
  );
}
