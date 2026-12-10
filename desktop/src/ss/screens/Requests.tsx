import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  type BadgeTone,
  Card,
  DropdownTrigger,
  PageTitle,
  StatTile,
  Table,
  type TableColumn,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { formatAge } from "./keeping.ts";
import {
  ChipGroup,
  ClientCell,
  Pager,
  RowAction,
  TileRow,
} from "./KeepingParts.tsx";
import {
  REQUESTS_FILTERS,
  type RequestCameInVm,
  type RequestRowVm,
  type RequestState,
  type RequestsFilterId,
  type RequestsVm,
  type RequestWithVm,
} from "./Requests.vm.ts";

// admin/Requests: what clients have asked for. Four figures, the filter chips with their counts, the table with who has each
// request and how long it has waited, and the pager. The rows, the open chip and the page are the model's: the screen reports
// what was chosen and shows the next model.

export type RequestsScreenProps = {
  vm: RequestsVm;
  /** A chip other than the open one was pressed. */
  onFilter?: (filter: RequestsFilterId) => void;
  /** The "All clients" drop-down was pressed. Its menu belongs to the screen that wires this one. */
  onOpenClientFilter?: () => void;
  /** Previous or Next was pressed, with the cursor the model gave for that way. */
  onPage?: (direction: "previous" | "next", cursor: string | null) => void;
  /** Open on a row was pressed. */
  onOpen?: (id: string) => Promise<void> | void;
};

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const DANGER: CSSProperties = {
  color: "var(--ss-color-danger)",
  fontSize: "var(--ss-type-stat-caption-size)",
  fontWeight: "var(--ss-type-stat-caption-weight)",
};

const STATE_TONE: Record<RequestState, BadgeTone> = {
  needsYou: "danger",
  beingDone: "info",
  answered: "info",
};

const COLUMNS: readonly TableColumn[] = [
  { key: "client", header: t("requests.columns.client"), rowHeader: true },
  { key: "asks", header: t("requests.columns.asks") },
  { key: "cameIn", header: t("requests.columns.cameIn") },
  { key: "with", header: t("requests.columns.with") },
  { key: "age", header: t("requests.columns.age") },
  { key: "state", header: t("requests.columns.state"), hideHeader: true },
  {
    key: "open",
    header: t("requests.columns.open"),
    align: "right",
    hideHeader: true,
  },
];

function cameInLabel(cameIn: RequestCameInVm): string {
  return cameIn.kind === "portal"
    ? t(`requests.cameIn.${cameIn.place}`)
    : t(`requests.cameIn.passedOn.${cameIn.how}`, { person: cameIn.person });
}

function withLabel(who: RequestWithVm): string {
  return who.kind === "you" ? t("requests.with.you") : who.name;
}

function rowOf(row: RequestRowVm, onOpen: RequestsScreenProps["onOpen"]) {
  return {
    id: row.id,
    cells: {
      client: <ClientCell initials={row.initials} name={row.business} />,
      asks: row.asks,
      cameIn: cameInLabel(row.cameIn),
      with: withLabel(row.with),
      age: formatAge(row.ageSeconds),
      state: (
        <Badge tone={STATE_TONE[row.state]} inline>
          {t(`requests.state.${row.state}`)}
        </Badge>
      ),
      open: (
        <RowAction
          label={t("requests.open")}
          rowName={row.business}
          onAct={onOpen ? () => onOpen(row.id) : undefined}
        />
      ),
    },
  };
}

/** The Requests list. */
export function RequestsScreen({
  vm,
  onFilter,
  onOpenClientFilter,
  onPage,
  onOpen,
}: RequestsScreenProps) {
  const { tiles } = vm;
  return (
    <AdminShell
      nav={<AdminNav active="requests" counts={{ needs: vm.needsCount }} />}
    >
      <div style={HEAD}>
        <PageTitle surface="admin">{t("requests.title")}</PageTitle>
        <DropdownTrigger onClick={() => onOpenClientFilter?.()}>
          {vm.client ?? t("requests.allClients")}
        </DropdownTrigger>
      </div>
      <TileRow>
        <StatTile label={t("requests.tiles.open")} value={tiles.open} />
        <StatTile
          label={t("requests.tiles.waiting")}
          value={tiles.waitingForYou}
          caption={
            tiles.oldestWaitingSeconds === null ? undefined : (
              <span style={DANGER}>
                {t("requests.tiles.oldest", {
                  age: formatAge(tiles.oldestWaitingSeconds),
                })}
              </span>
            )
          }
        />
        <StatTile label={t("requests.tiles.done")} value={tiles.doneThisWeek} />
        <StatTile
          label={t("requests.tiles.usual")}
          value={formatAge(tiles.usualSeconds)}
        />
      </TileRow>
      <Card>
        <ChipGroup
          label={t("requests.filters.label")}
          chips={REQUESTS_FILTERS.map((id) => ({
            id,
            label: t(`requests.filters.${id}`),
            count: vm.counts[id],
          }))}
          selected={vm.filter}
          onChoose={onFilter}
        />
        <Table
          label={t("requests.table.label")}
          columns={COLUMNS}
          rows={vm.rows.map((row) => rowOf(row, onOpen))}
        />
        <Pager page={vm.page} onPage={onPage} />
      </Card>
    </AdminShell>
  );
}
