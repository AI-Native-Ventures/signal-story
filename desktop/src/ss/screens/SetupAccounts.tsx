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
import { ClientCell, RowAction, TileRow } from "./KeepingParts.tsx";
import type {
  AccountRowVm,
  AccountState,
  AccountsVm,
} from "./SetupAccounts.vm.ts";
import { SetupFrame, type SetupTabId } from "./SetupTabs.tsx";

// admin/ClientAccounts: Setup, Client accounts. Three figures, and a table of what access we hold for each client we post for.
// A state is a badge in its colour pair; "Not needed" is plain muted text, as the board draws it. Nudge on a row asks the
// client for what is missing and sends once while it is running.

export type SetupAccountsScreenProps = {
  vm: AccountsVm;
  /** A tab of Setup other than this one was pressed. */
  onTab?: (tab: SetupTabId) => void;
  /** Nudge on a row. While the promise it returns is pending the button is busy and a second press sends nothing. */
  onNudge?: (id: string) => Promise<void> | void;
};

const DANGER: CSSProperties = {
  color: "var(--ss-color-danger)",
  fontSize: "var(--ss-type-stat-caption-size)",
  fontWeight: "var(--ss-type-stat-caption-weight)",
};
// The board's grey for "Not needed" is the field-border grey (#8A8A94), the lightest text the palette has.
const NOT_NEEDED: CSSProperties = { color: "var(--ss-color-input-border)" };

const STATE_TONE: Record<Exclude<AccountState, "notNeeded">, BadgeTone> = {
  have: "success",
  missing: "danger",
  claiming: "info",
  pointing: "info",
  mustLogIn: "attention",
  waitingForLogin: "attention",
};

const COLUMNS: readonly TableColumn[] = [
  {
    key: "client",
    header: t("setup.accounts.columns.client"),
    rowHeader: true,
  },
  { key: "facebook", header: t("setup.accounts.columns.facebook") },
  { key: "instagram", header: t("setup.accounts.columns.instagram") },
  { key: "google", header: t("setup.accounts.columns.google") },
  { key: "website", header: t("setup.accounts.columns.website") },
  {
    key: "action",
    header: t("setup.accounts.columns.action"),
    align: "right",
    hideHeader: true,
  },
];

function StateCell({ state }: { state: AccountState }) {
  const label = t(`setup.accounts.states.${state}`);
  if (state === "notNeeded") return <span style={NOT_NEEDED}>{label}</span>;
  return (
    <Badge tone={STATE_TONE[state]} inline>
      {label}
    </Badge>
  );
}

function rowOf(
  row: AccountRowVm,
  onNudge: SetupAccountsScreenProps["onNudge"],
) {
  return {
    id: row.id,
    cells: {
      client: <ClientCell initials={row.initials} name={row.business} />,
      facebook: <StateCell state={row.facebook} />,
      instagram: <StateCell state={row.instagram} />,
      google: <StateCell state={row.google} />,
      website: <StateCell state={row.website} />,
      action: (
        <RowAction
          label={t("setup.actions.nudge")}
          rowName={row.business}
          onAct={onNudge ? () => onNudge(row.id) : undefined}
        />
      ),
    },
  };
}

/** Setup, Client accounts. */
export function SetupAccountsScreen({
  vm,
  onTab,
  onNudge,
}: SetupAccountsScreenProps) {
  const { tiles } = vm;
  return (
    <SetupFrame needsCount={vm.needsCount} active="accounts" onTab={onTab}>
      <TileRow>
        <StatTile
          label={t("setup.accounts.tiles.postedFor")}
          value={tiles.postedFor}
        />
        <StatTile
          label={t("setup.accounts.tiles.missing")}
          value={tiles.accessMissing}
          caption={
            tiles.accessMissing > 0 ? (
              <span style={DANGER}>{t("setup.accounts.tiles.blocks")}</span>
            ) : undefined
          }
        />
        <StatTile
          label={t("setup.accounts.tiles.google")}
          value={tiles.googleCareClients}
        />
      </TileRow>
      <Card>
        <Table
          label={t("setup.accounts.table.label")}
          columns={COLUMNS}
          rows={vm.rows.map((row) => rowOf(row, onNudge))}
        />
      </Card>
    </SetupFrame>
  );
}
