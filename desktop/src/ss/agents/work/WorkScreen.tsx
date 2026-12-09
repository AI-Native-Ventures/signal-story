import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  Button,
  Card,
  FilterChip,
  isPlainLeftClick,
  StatTile,
  Table,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { AgentFrame, type AgentFrameTab } from "../AgentFrame.tsx";
import { TileRow } from "../TileRow.tsx";
import { VisuallyHidden } from "../VisuallyHidden.tsx";
import { WORK_TABS, type WorkTab, type WorkVm } from "./WorkScreen.vm.ts";

// admin/AgentWork: one agent's Work tab. The header and tab strip are AgentFrame; below it four figures, then the jobs with a
// chip each for today, held back and this week. The open chip is `vm.tab` and the rows are the model's: choosing another chip
// only reports it, and the rows change when the caller sends the next model.

const CHIPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const DANGER: CSSProperties = {
  color: "var(--ss-color-danger)",
  fontSize: "var(--ss-type-stat-caption-size)",
  fontWeight: "var(--ss-type-stat-caption-weight)",
};
const BUSINESS: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};

const TAB_KEY: Record<WorkTab, string> = {
  today: "p6.agentWork.tabs.today",
  held_back: "p6.agentWork.tabs.heldBack",
  week: "p6.agentWork.tabs.week",
};

export type WorkScreenProps = {
  vm: WorkVm;
  /** A chip other than the open one was pressed. The open chip changes when the caller changes the view model. */
  onFilter?: (tab: WorkTab) => void;
  /** Open on a row was pressed. */
  onOpenJob?: (jobId: string) => void;
  /** The On switch was used; `on` is the value it asks for. The switch moves only when `vm.agent.on` changes. */
  onToggleOn?: (on: boolean) => void;
  /** Pause was pressed. */
  onPause?: () => void;
  /** "Talk to <agent>" was pressed. */
  onTalk?: () => void;
  /** A tab other than Work or Talk was pressed. */
  onTab?: (tab: AgentFrameTab) => void;
};

/** One agent's Work tab. */
export function WorkScreen({
  vm,
  onFilter,
  onOpenJob,
  onToggleOn,
  onPause,
  onTalk,
  onTab,
}: WorkScreenProps) {
  const { tiles } = vm;
  const counts: Record<WorkTab, number> = {
    today: vm.counts.today,
    held_back: vm.counts.heldBack,
    week: vm.counts.week,
  };
  const navigate = (tab: AgentFrameTab) => {
    if (tab === "talk") onTalk?.();
    else if (tab !== "work") onTab?.(tab);
  };
  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
      <AgentFrame
        agent={vm.agent}
        tab="work"
        onToggle={onToggleOn}
        onPause={onPause}
        onNavigate={navigate}
      >
        <TileRow>
          <StatTile
            label={t("p6.agentWork.tiles.jobsToday")}
            value={tiles.jobsToday}
          />
          <StatTile
            label={t("p6.agentWork.tiles.withoutPerson")}
            value={tiles.withoutPerson}
          />
          <StatTile
            label={t("p6.agentWork.tiles.heldBack")}
            value={tiles.heldBack.count}
            caption={
              tiles.heldBack.business === undefined ? undefined : (
                <span style={DANGER}>{tiles.heldBack.business}</span>
              )
            }
          />
          <StatTile
            label={t("p6.agentWork.tiles.usualTime")}
            value={tiles.usualTime}
          />
        </TileRow>
        <Card>
          {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw */}
          <div
            role="group"
            aria-label={t("p6.agentWork.tabs.label")}
            style={CHIPS}
          >
            {WORK_TABS.map((tab) => (
              <FilterChip
                key={tab}
                label={t(TAB_KEY[tab])}
                count={counts[tab]}
                selected={vm.tab === tab}
                onChange={() => {
                  if (vm.tab !== tab) onFilter?.(tab);
                }}
              />
            ))}
          </div>
          <Table
            label={t("p6.agentWork.table.label")}
            columns={[
              {
                key: "business",
                header: t("p6.agentWork.table.business"),
                rowHeader: true,
              },
              { key: "job", header: t("p6.agentWork.table.job") },
              { key: "started", header: t("p6.agentWork.table.started") },
              { key: "took", header: t("p6.agentWork.table.took") },
              {
                key: "state",
                header: t("p6.agentWork.table.state"),
                hideHeader: true,
              },
              {
                key: "open",
                header: t("p6.agentWork.table.open"),
                align: "right",
                hideHeader: true,
              },
            ]}
            rows={vm.rows.map((row) => ({
              id: row.id,
              cells: {
                business: <span style={BUSINESS}>{row.business}</span>,
                job: row.job,
                started: row.started,
                took: row.took ?? row.state,
                state: (
                  <Badge tone={row.tone} inline>
                    {row.badge ?? row.state}
                  </Badge>
                ),
                open: (
                  <Button
                    size="admin-34"
                    variant="secondary"
                    href={`#job/${row.open}`}
                    onClick={(event) => {
                      if (!onOpenJob || !isPlainLeftClick(event)) return;
                      event.preventDefault();
                      onOpenJob(row.open);
                    }}
                  >
                    {t("p6.agentWork.table.open")}
                    <VisuallyHidden>{` ${row.business}`}</VisuallyHidden>
                  </Button>
                ),
              },
            }))}
          />
        </Card>
      </AgentFrame>
    </AdminShell>
  );
}
