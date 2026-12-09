import { t } from "@signal-story/i18n";
import {
  AgentPortrait,
  Badge,
  Button,
  Card,
  DropdownTrigger,
  Table,
  ThumbPlaceholder,
  navigateClick,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import { BrowserShell } from "../BrowserShell.tsx";
import { FactRows } from "../FactRows.tsx";
import { VisuallyHidden } from "../VisuallyHidden.tsx";
import type { HistoryVm, RunDetailVm } from "./HistoryScreen.vm.ts";

// admin/BrowserRun: the day's browser runs in a table, and under it the steps of the run that is open. Library parts and
// tokens only (scripts/ss-screen-rules.mjs).

const AGENT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};
const STEPS: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "repeat(5, minmax(0, 1fr))",
  gap: "var(--ss-space-12)",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const STEP: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const STEP_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const STEP_TIME: CSSProperties = {
  fontSize: "var(--ss-type-micro-size)",
  color: "var(--ss-color-muted)",
};
const FACTS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const FACTS_COLUMN: CSSProperties = {
  flex: "1 1 300px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};

export type HistoryScreenProps = {
  vm: HistoryVm;
  /** A plain left click on a run's Open. A Cmd, Ctrl or Shift click opens its link in a new tab. */
  onOpen?: (id: string, event: MouseEvent<HTMLElement>) => void;
  /** The day button was pressed: the parent shows its day picker and updates `vm.day`. */
  onChooseDay?: () => void;
};

function Detail({ run }: { run: RunDetailVm }): ReactNode {
  return (
    <Card
      title={run.title}
      action={<Badge tone={run.outcomeTone}>{run.outcome}</Badge>}
    >
      <ol style={STEPS}>
        {run.steps.map((step) => (
          <li key={`${step.time}-${step.title}`} style={STEP}>
            <ThumbPlaceholder height={110} />
            <span style={STEP_TITLE}>{step.title}</span>
            <span style={STEP_TIME}>{step.time}</span>
          </li>
        ))}
      </ol>
      <div style={FACTS}>
        <div style={FACTS_COLUMN}>
          <FactRows
            rows={[
              {
                id: "took",
                label: t("p6.browserHistory.took"),
                value: run.took,
              },
              {
                id: "approved",
                label: t("p6.browserHistory.approvedBy"),
                value: run.approvedBy,
              },
            ]}
          />
        </div>
        <div style={FACTS_COLUMN}>
          <FactRows
            rows={[
              {
                id: "saved",
                label: t("p6.browserHistory.savedOn"),
                value: run.savedOn,
              },
              {
                id: "sees",
                label: t("p6.browserHistory.clientSees"),
                value: run.clientSees,
              },
            ]}
          />
        </div>
      </div>
    </Card>
  );
}

export function HistoryScreen({ vm, onOpen, onChooseDay }: HistoryScreenProps) {
  const open = vm.open;
  return (
    <BrowserShell
      needsCount={vm.needsCount}
      tabs={vm.tabs}
      active="history"
      actions={
        <DropdownTrigger
          label={t("p6.browserHistory.dayLabel", { day: vm.day })}
          onClick={() => onChooseDay?.()}
        >
          {vm.day}
        </DropdownTrigger>
      }
    >
      <Card>
        <Table
          label={t("p6.browserHistory.tableLabel")}
          columns={[
            { key: "time", header: t("p6.browserHistory.columns.when") },
            { key: "agent", header: t("p6.browserHistory.columns.agent") },
            {
              key: "did",
              header: t("p6.browserHistory.columns.did"),
              rowHeader: true,
            },
            { key: "site", header: t("p6.browserHistory.columns.on") },
            {
              key: "outcome",
              header: t("p6.browserHistory.columns.outcome"),
              hideHeader: true,
            },
            {
              key: "open",
              header: t("p6.browserHistory.columns.open"),
              hideHeader: true,
              align: "right",
            },
          ]}
          rows={vm.rows.map((row) => ({
            id: row.id,
            cells: {
              time: row.time,
              agent: (
                <span style={AGENT}>
                  <AgentPortrait agent={row.agent} size={28} decorative />
                  <b>{t(`status.agents.${row.agent}`)}</b>
                </span>
              ),
              did: row.did,
              site: row.site,
              outcome: <Badge tone={row.outcomeTone}>{row.outcome}</Badge>,
              open: (
                <Button
                  size="admin-34"
                  variant="secondary"
                  href={`#browser/history/${row.id}`}
                  onClick={navigateClick(row.id, onOpen)}
                >
                  {t("p6.browserHistory.open")}
                  <VisuallyHidden>{row.did}</VisuallyHidden>
                </Button>
              ),
            },
          }))}
        />
      </Card>
      {open ? <Detail run={open} /> : null}
    </BrowserShell>
  );
}
