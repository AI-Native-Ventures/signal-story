import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Button,
  Card,
  DropdownTrigger,
  isPlainLeftClick,
  PageTitle,
  SearchField,
  Table,
  type TableColumn,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { useSyncedState } from "../shared/useSyncedState.ts";
import {
  type ClientRowVm,
  type ClientsDropdown,
  type ClientsFilterId,
  type ClientsVm,
  CLIENTS_FILTERS,
} from "./Clients.vm.ts";
import { addOnLabel, broughtInLabel, formatRand } from "./keeping.ts";
import { ChipGroup, Pager, PaymentBadge } from "./KeepingParts.tsx";

// admin/Clients: the list of paying clients. Chips with counts, the search box and three drop-downs, the table and the pager.
// The rows, the open chip and the page are the model's: the screen reports what was chosen and shows the next model.

export type ClientsScreenProps = {
  vm: ClientsVm;
  /** A chip other than the open one was pressed. */
  onFilter?: (filter: ClientsFilterId) => void;
  /** The search box text changed. The screen shows what is typed and takes the model's text again when that changes. */
  onSearch?: (search: string) => void;
  /** A drop-down was pressed. Its menu belongs to the screen that wires this one. */
  onOpenDropdown?: (dropdown: ClientsDropdown) => void;
  /** Previous or Next was pressed, with the cursor the model gave for that way. */
  onPage?: (direction: "previous" | "next", cursor: string | null) => void;
  /** A client's name was pressed. */
  onOpen?: (id: string) => void;
  /** Export was pressed. While the promise it returns is pending the button is busy and a second press sends nothing. */
  onExport?: () => Promise<void> | void;
};

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const FILTERS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};
const SEARCH: CSSProperties = { flex: "1 1 240px" };
const NAME_LINK: CSSProperties = {
  color: "var(--ss-color-ink)",
  textDecoration: "none",
};
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const PLACE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

const COLUMNS: readonly TableColumn[] = [
  { key: "client", header: t("clients.columns.client"), rowHeader: true },
  { key: "plan", header: t("clients.columns.plan") },
  { key: "addOns", header: t("clients.columns.addOns") },
  { key: "pays", header: t("clients.columns.pays"), align: "right" },
  { key: "payment", header: t("clients.columns.payment") },
  { key: "joined", header: t("clients.columns.joined") },
  { key: "broughtIn", header: t("clients.columns.broughtIn") },
];

function rowOf(row: ClientRowVm, onOpen?: ClientsScreenProps["onOpen"]) {
  return {
    id: row.id,
    cells: {
      client: (
        <a
          href={`#client/${row.id}`}
          style={NAME_LINK}
          onClick={(event) => {
            if (!onOpen || !isPlainLeftClick(event)) return;
            event.preventDefault();
            onOpen(row.id);
          }}
        >
          <span style={NAME}>{row.name}</span>
          <span style={PLACE}>
            {t("clients.place", { trade: row.trade, area: row.area })}
          </span>
        </a>
      ),
      plan: formatRand(row.planCents),
      addOns: row.addOns.map(addOnLabel).join(", "),
      pays: formatRand(row.paysCents),
      payment: <PaymentBadge payment={row.payment} />,
      joined: row.joined,
      broughtIn: broughtInLabel(row.broughtIn),
    },
  };
}

/** The Clients list. */
export function ClientsScreen({
  vm,
  onFilter,
  onSearch,
  onOpenDropdown,
  onPage,
  onOpen,
  onExport,
}: ClientsScreenProps) {
  // What is typed shows at once; when the model's text changes (a refetch, a reset) it replaces what was typed.
  const [search, setSearch] = useSyncedState(vm.search);
  const exporting = useGuardedAction(onExport, "Export clients");
  return (
    <AdminShell
      nav={<AdminNav active="clients" counts={{ needs: vm.needsCount }} />}
    >
      <div style={HEAD}>
        <PageTitle surface="admin">{t("clients.title")}</PageTitle>
        <Button
          size="admin-34"
          variant="secondary"
          loading={exporting.pending}
          onClick={() => exporting.run()}
        >
          {t("clients.export")}
        </Button>
      </div>
      <ChipGroup
        label={t("clients.filters.label")}
        chips={CLIENTS_FILTERS.map((id) => ({
          id,
          label: t(`clients.filters.${id}`),
          count: vm.counts[id],
        }))}
        selected={vm.filter}
        onChoose={onFilter}
      />
      <Card>
        <div style={FILTERS}>
          <div style={SEARCH}>
            <SearchField
              ariaLabel={t("clients.search.label")}
              placeholder={t("clients.search.placeholder")}
              value={search}
              onChange={(value) => {
                setSearch(value);
                onSearch?.(value);
              }}
            />
          </div>
          <DropdownTrigger onClick={() => onOpenDropdown?.("trade")}>
            {vm.filters.trade ?? t("clients.dropdowns.trade")}
          </DropdownTrigger>
          <DropdownTrigger onClick={() => onOpenDropdown?.("area")}>
            {vm.filters.area ?? t("clients.dropdowns.area")}
          </DropdownTrigger>
          <DropdownTrigger onClick={() => onOpenDropdown?.("broughtIn")}>
            {vm.filters.broughtIn ?? t("clients.dropdowns.broughtIn")}
          </DropdownTrigger>
        </div>
        <Table
          label={t("clients.table.label")}
          columns={COLUMNS}
          rows={vm.rows.map((row) => rowOf(row, onOpen))}
        />
        <Pager page={vm.page} onPage={onPage} />
      </Card>
    </AdminShell>
  );
}
