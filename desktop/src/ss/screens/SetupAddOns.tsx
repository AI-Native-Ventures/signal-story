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
import { addOnLabel } from "./keeping.ts";
import { ClientCell, RowAction, TileRow } from "./KeepingParts.tsx";
import type {
  AddOnRowVm,
  AddOnStep,
  AddOnWithVm,
  AddOnsVm,
} from "./SetupAddOns.vm.ts";
import { SetupFrame, type SetupTabId } from "./SetupTabs.tsx";

// admin/Setups: Setup, Add-ons. Three figures and the add-ons being set up, each with the step it is on and who has the next
// move. The rows are the model's: the screen reports what was pressed.

export type SetupAddOnsScreenProps = {
  vm: AddOnsVm;
  /** A tab of Setup other than this one was pressed. */
  onTab?: (tab: SetupTabId) => void;
  /** Open on a row. While the promise it returns is pending the button is busy and a second press sends nothing. */
  onOpen?: (id: string) => Promise<void> | void;
  /** Nudge on a row: asks the client for what is missing. Sends once while it is running. */
  onNudge?: (id: string) => Promise<void> | void;
};

const ADD_ON: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};

const STEP_TONE: Record<AddOnStep, BadgeTone> = {
  instagramMissing: "danger",
  waitingMenu: "attention",
  claimingGoogle: "info",
  introduced: "success",
};

const COLUMNS: readonly TableColumn[] = [
  { key: "client", header: t("setup.addOns.columns.client"), rowHeader: true },
  { key: "addOn", header: t("setup.addOns.columns.addOn") },
  { key: "step", header: t("setup.addOns.columns.step") },
  { key: "with", header: t("setup.addOns.columns.with") },
  { key: "since", header: t("setup.addOns.columns.since") },
  {
    key: "action",
    header: t("setup.addOns.columns.action"),
    align: "right",
    hideHeader: true,
  },
];

function stepLabel(row: AddOnRowVm): string {
  return row.step === "introduced"
    ? t("setup.addOns.steps.introduced", { name: row.introducedBy })
    : t(`setup.addOns.steps.${row.step}`);
}

function withLabel(who: AddOnWithVm): string {
  return who.kind === "client" ? t("setup.addOns.withClient") : who.name;
}

/** Setup, Add-ons. */
export function SetupAddOnsScreen({
  vm,
  onTab,
  onOpen,
  onNudge,
}: SetupAddOnsScreenProps) {
  const { tiles } = vm;
  return (
    <SetupFrame needsCount={vm.needsCount} active="addOns" onTab={onTab}>
      <TileRow>
        <StatTile
          label={t("setup.addOns.tiles.beingSetUp")}
          value={tiles.beingSetUp}
        />
        <StatTile
          label={t("setup.addOns.tiles.waiting")}
          value={tiles.waitingForClient}
        />
        <StatTile
          label={t("setup.addOns.tiles.running")}
          value={tiles.running}
        />
      </TileRow>
      <Card>
        <Table
          label={t("setup.addOns.table.label")}
          columns={COLUMNS}
          rows={vm.rows.map((row) => {
            const handler = row.action === "open" ? onOpen : onNudge;
            return {
              id: row.id,
              cells: {
                client: (
                  <ClientCell initials={row.initials} name={row.business} />
                ),
                addOn: <span style={ADD_ON}>{addOnLabel(row.addOn)}</span>,
                step: (
                  <Badge tone={STEP_TONE[row.step]} inline>
                    {stepLabel(row)}
                  </Badge>
                ),
                with: withLabel(row.with),
                since: row.since,
                action: (
                  <RowAction
                    label={t(`setup.actions.${row.action}`)}
                    rowName={row.business}
                    onAct={handler ? () => handler(row.id) : undefined}
                  />
                ),
              },
            };
          })}
        />
      </Card>
    </SetupFrame>
  );
}
