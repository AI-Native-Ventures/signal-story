import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  Button,
  Card,
  CheckBadge,
  FilterChip,
  HairlineRow,
  StatTile,
  StepMarker,
  Table,
  VisuallyHidden,
  navigateClick,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { ClientCell } from "./ClientCell.tsx";
import { GuardedButton } from "./GuardedButton.tsx";
import { RevenueHeader } from "./RevenueHeader.tsx";
import type { RevenueTab } from "./RevenueTabs.tsx";
import {
  HAND_OVER_STEPS,
  LEAVING_TABS,
  type HandOverStepId,
  type HandOverStepVm,
  type LeavingAction,
  type LeavingRowVm,
  type LeavingTab,
  type LeavingVm,
} from "./RevenueLeaving.vm.ts";
import { StatTileRow } from "./StatTileRow.tsx";
import { formatRand } from "./randFormat.ts";

// admin/Leaving: Revenue, the Leaving tab. Four numbers, four tabs, who is going and what happens to each, and the steps of
// handing over a bought website. Win back and Hand over are buttons only: the rules behind them are the server's. Library
// parts and tokens only (scripts/ss-screen-rules.mjs).

const DOWN: CSSProperties = { color: "var(--ss-color-danger)" };
const MARK: CSSProperties = {
  flex: "none",
  display: "flex",
  marginTop: 1,
};
const STEP_TEXT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const STEP_NOTE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-helper-weight)",
  color: "var(--ss-color-muted)",
};
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };

const TAB_KEY: Record<LeavingTab, string> = {
  cancelling: "p4.leaving.tabs.cancelling",
  buying: "p4.leaving.tabs.buying",
  paused: "p4.leaving.tabs.paused",
  gone: "p4.leaving.tabs.gone",
};
const ACTION_KEY: Record<LeavingAction, string> = {
  win_back: "p4.leaving.winBack",
  open: "p4.leaving.open",
  hand_over: "p4.leaving.handOver",
};
const STEP_KEY: Record<HandOverStepId, string> = {
  paid: "p4.leaving.steps.paid",
  address: "p4.leaving.steps.address",
  files: "p4.leaving.steps.files",
  payments: "p4.leaving.steps.payments",
};

export type RevenueLeavingScreenProps = {
  vm: LeavingVm;
  onChoosePeriod?: () => void;
  onExport?: () => Promise<void> | void;
  /** A Revenue tab was chosen (plain left click). */
  onTab?: (tab: RevenueTab, event: MouseEvent<HTMLElement>) => void;
  /** A Leaving tab (Cancelling, Buying, Paused, Gone) was chosen; the parent loads it and updates `vm.tab`. */
  onLeavingTab?: (tab: LeavingTab) => void;
  /** "Win back" on a row: the parent starts a win-back for that client. */
  onWinBack?: (id: string) => Promise<void> | void;
  /** "Hand over" on a row: the parent starts handing the bought website over. */
  onHandOver?: (id: string) => Promise<void> | void;
  /** A plain left click on a row's Open. */
  onOpen?: (id: string, event: MouseEvent<HTMLElement>) => void;
};

function stepLine(step: HandOverStepVm, priceCents: number): string {
  return t(STEP_KEY[step.id], { price: formatRand(priceCents) });
}

export function RevenueLeavingScreen({
  vm,
  onChoosePeriod,
  onExport,
  onTab,
  onLeavingTab,
  onWinBack,
  onHandOver,
  onOpen,
}: RevenueLeavingScreenProps) {
  const actionCell = (row: LeavingRowVm) => {
    const name = `${row.client}`;
    if (row.action === "open") {
      return (
        <Button
          size="admin-34"
          variant="secondary"
          href={`#revenue/leaving/${row.id}`}
          onClick={navigateClick(row.id, onOpen)}
        >
          {t(ACTION_KEY.open)}
          <VisuallyHidden>{name}</VisuallyHidden>
        </Button>
      );
    }
    const run = row.action === "win_back" ? onWinBack : onHandOver;
    return (
      <GuardedButton
        label={t(ACTION_KEY[row.action])}
        forName={name}
        logLabel={row.action === "win_back" ? "Win back" : "Hand over"}
        failedText={t(
          row.action === "win_back"
            ? "p4.leaving.winBackFailed"
            : "p4.leaving.handOverFailed",
        )}
        onRun={() => run?.(row.id)}
      />
    );
  };

  return (
    <AdminShell
      nav={<AdminNav active="revenue" counts={{ needs: vm.needsCount }} />}
    >
      <RevenueHeader
        active="leaving"
        period={vm.period}
        onChoosePeriod={onChoosePeriod}
        onExport={onExport}
        onTab={onTab}
      />
      <StatTileRow>
        <StatTile
          label={t("p4.leaving.tiles.cancelling")}
          value={vm.cancelling.count}
          caption={
            <span style={DOWN}>
              {t("p4.leaving.tiles.aMonth", {
                amount: formatRand(vm.cancelling.monthlyCents),
              })}
            </span>
          }
        />
        <StatTile
          label={t("p4.leaving.tiles.buying")}
          value={vm.buying.count}
          caption={t("p4.leaving.tiles.once", {
            amount: formatRand(vm.buying.onceCents),
          })}
        />
        <StatTile label={t("p4.leaving.tiles.paused")} value={vm.paused} />
        <StatTile
          label={t("p4.leaving.tiles.wonBack")}
          value={vm.wonBackThisMonth}
        />
      </StatTileRow>
      <Card>
        {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
        <div
          role="group"
          aria-label={t("p4.leaving.tabs.label")}
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: "var(--ss-space-8)",
          }}
        >
          {LEAVING_TABS.map((tab) => (
            <FilterChip
              key={tab}
              label={t(TAB_KEY[tab])}
              count={vm.tabCounts[tab]}
              selected={vm.tab === tab}
              onChange={() => {
                if (vm.tab !== tab) onLeavingTab?.(tab);
              }}
            />
          ))}
        </div>
        <Table
          label={t("p4.leaving.tableLabel")}
          columns={[
            { key: "client", header: t("p4.leaving.columns.client") },
            { key: "why", header: t("p4.leaving.columns.why") },
            {
              key: "pays",
              header: t("p4.leaving.columns.pays"),
              align: "right",
            },
            { key: "lastDay", header: t("p4.leaving.columns.lastDay") },
            { key: "what", header: t("p4.leaving.columns.what") },
            {
              key: "entrepreneur",
              header: t("p4.leaving.columns.entrepreneur"),
            },
            {
              key: "action",
              header: t("p4.leaving.columns.action"),
              hideHeader: true,
              align: "right",
            },
          ]}
          rows={vm.rows.map((row) => ({
            id: row.id,
            cells: {
              client: <ClientCell name={row.client} initials={row.initials} />,
              why: row.why,
              pays: formatRand(row.paysCents),
              lastDay: row.lastDay,
              what:
                row.outcome.kind === "website_down" ? (
                  <Badge tone="danger" inline>
                    {t("p4.leaving.outcome.websiteDown")}
                  </Badge>
                ) : (
                  <Badge tone="info" inline>
                    {t("p4.leaving.outcome.buying", {
                      price: formatRand(row.outcome.priceCents),
                    })}
                  </Badge>
                ),
              entrepreneur: row.entrepreneur ?? t("p4.leaving.noEntrepreneur"),
              action: actionCell(row),
            },
          }))}
        />
      </Card>
      {vm.handOver ? (
        <Card title={t("p4.leaving.handOverTitle")}>
          <div style={LIST}>
            {HAND_OVER_STEPS.map((id) => {
              const step = vm.handOver?.steps.find((s) => s.id === id);
              if (!step || !vm.handOver) return null;
              return (
                <HairlineRow
                  key={id}
                  surface="admin"
                  align="start"
                  justify="start"
                >
                  <span style={MARK}>
                    {step.state === "done" ? (
                      <CheckBadge size={22} label={t("p4.leaving.stepDone")} />
                    ) : (
                      <StepMarker
                        state="alert"
                        surface="admin"
                        label={t("p4.leaving.stepNotYet")}
                      />
                    )}
                  </span>
                  <span style={STEP_TEXT}>
                    {stepLine(step, vm.handOver.priceCents)}
                    {step.state === "waiting" && step.waitingFor ? (
                      <span style={STEP_NOTE}>
                        {t("p4.leaving.waitingFor", { who: step.waitingFor })}
                      </span>
                    ) : null}
                  </span>
                </HairlineRow>
              );
            })}
          </div>
        </Card>
      ) : null}
    </AdminShell>
  );
}
