import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Card,
  StatTile,
  Table,
  type TableColumn,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { formatAge } from "./keeping.ts";
import { ChipGroup, ClientCell, RowAction, TileRow } from "./KeepingParts.tsx";
import {
  GOING_LIVE_TABS,
  type GoingLiveRowVm,
  type GoingLiveStep,
  type GoingLiveTab,
  type GoingLiveVm,
} from "./SetupGoingLive.vm.ts";
import { SetupFrame, type SetupTabId } from "./SetupTabs.tsx";

// admin/Setup: Setup, Going live. Four figures, the chips (To do, Live, Renewals) and the clients paid but not yet live with
// the step each one is on. The rows and the open chip are the model's: the screen reports what was chosen.

export type SetupGoingLiveScreenProps = {
  vm: GoingLiveVm;
  /** A tab of Setup other than this one was pressed. */
  onTab?: (tab: SetupTabId) => void;
  /** A chip other than the open one was pressed. */
  onFilter?: (tab: GoingLiveTab) => void;
  /** Open on a row. While the promise it returns is pending the button is busy and a second press sends nothing. */
  onOpen?: (id: string) => Promise<void> | void;
  /** Nudge on a row: asks the client for what is missing. Sends once while it is running. */
  onNudge?: (id: string) => Promise<void> | void;
  /** The help button on a row (a client who is stuck). Sends once while it is running. */
  onHelp?: (id: string) => Promise<void> | void;
};

const DANGER: CSSProperties = {
  color: "var(--ss-color-danger)",
  fontSize: "var(--ss-type-stat-caption-size)",
  fontWeight: "var(--ss-type-stat-caption-weight)",
};
const ADDRESS: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};

const STEP_TONE: Record<GoingLiveStep, BadgeTone> = {
  buyingAddress: "info",
  pointing: "info",
  checksBeforeLive: "info",
  cannotLogIn: "danger",
  waitingForLogin: "attention",
};

const COLUMNS: readonly TableColumn[] = [
  {
    key: "client",
    header: t("setup.goingLive.columns.client"),
    rowHeader: true,
  },
  { key: "address", header: t("setup.goingLive.columns.address") },
  {
    key: "source",
    header: t("setup.goingLive.columns.source"),
    hideHeader: true,
  },
  { key: "step", header: t("setup.goingLive.columns.step") },
  { key: "since", header: t("setup.goingLive.columns.since") },
  {
    key: "action",
    header: t("setup.goingLive.columns.action"),
    align: "right",
    hideHeader: true,
  },
];

/** Setup, Going live. */
export function SetupGoingLiveScreen({
  vm,
  onTab,
  onFilter,
  onOpen,
  onNudge,
  onHelp,
}: SetupGoingLiveScreenProps) {
  const { tiles } = vm;
  const act = (row: GoingLiveRowVm) => {
    const handler =
      row.action === "open"
        ? onOpen
        : row.action === "nudge"
          ? onNudge
          : onHelp;
    return handler ? () => handler(row.id) : undefined;
  };
  return (
    <SetupFrame needsCount={vm.needsCount} active="goingLive" onTab={onTab}>
      <TileRow>
        <StatTile
          label={t("setup.goingLive.tiles.goingLive")}
          value={tiles.goingLive}
          caption={t("setup.goingLive.tiles.paidNotLive")}
        />
        <StatTile
          label={t("setup.goingLive.tiles.addresses")}
          value={tiles.addressesToConnect}
        />
        <StatTile
          label={t("setup.goingLive.tiles.stuck")}
          value={tiles.stuck.count}
          caption={
            tiles.stuck.business === undefined ||
            tiles.stuck.ageSeconds === undefined ? undefined : (
              <span style={DANGER}>
                {t("setup.goingLive.tiles.stuckLine", {
                  business: tiles.stuck.business,
                  age: formatAge(tiles.stuck.ageSeconds),
                })}
              </span>
            )
          }
        />
        <StatTile
          label={t("setup.goingLive.tiles.renewals")}
          value={tiles.renewalsIn30Days}
        />
      </TileRow>
      <Card>
        <ChipGroup
          label={t("setup.goingLive.filters.label")}
          chips={GOING_LIVE_TABS.map((id) => ({
            id,
            label: t(`setup.goingLive.filters.${id}`),
            count: vm.counts[id],
          }))}
          selected={vm.tab}
          onChoose={onFilter}
        />
        <Table
          label={t("setup.goingLive.table.label")}
          columns={COLUMNS}
          rows={vm.rows.map((row) => ({
            id: row.id,
            cells: {
              client: (
                <ClientCell initials={row.initials} name={row.business} />
              ),
              address: <span style={ADDRESS}>{row.address}</span>,
              source: t(`setup.goingLive.source.${row.source}`),
              step: (
                <Badge tone={STEP_TONE[row.step]} inline>
                  {t(`setup.goingLive.steps.${row.step}`)}
                </Badge>
              ),
              since: row.since,
              action: (
                <RowAction
                  label={t(`setup.actions.${row.action}`)}
                  rowName={row.business}
                  onAct={act(row)}
                />
              ),
            },
          }))}
        />
      </Card>
    </SetupFrame>
  );
}
