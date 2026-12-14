import { t } from "@signal-story/i18n";
import {
  AdminNav,
  Avatar,
  Badge,
  type BadgeTone,
  Button,
  Card,
  DropdownTrigger,
  FilterChip,
  isPlainLeftClick,
  PageTitle,
  SearchField,
  Table,
  type TableColumn,
  UnderlineTabs,
} from "@signal-story/ui";
import { type CSSProperties, type ReactNode, useState } from "react";
import type {
  LeadRowAction,
  LeadRowVm,
  LeadStageId,
  LeadsListVm,
  LeadWhatsappStatus,
} from "./LeadsList.vm.ts";

// admin/LeadsList: the Leads tab of Lead discovery. Everything is a library component; the few arrangements below
// (header row, filter row, the business cell and the pager line) are the board's own layout, built from tokens.

export type LeadsListTab = "discover" | "campaigns" | "leads";

export type LeadsFilter = "whatsapp" | "campaign" | "location";

export type LeadsListScreenProps = {
  vm: LeadsListVm;
  /** A page tab of Lead discovery was chosen. */
  onTab?: (tab: LeadsListTab) => void;
  /** A stage chip was chosen. */
  onFilter?: (stage: LeadStageId) => void;
  /** The search box text changed. The screen shows what is typed and takes the VM's text again when that changes. */
  onSearch?: (search: string) => void;
  /** A filter dropdown was pressed. Its menu belongs to the screen that wires this one. */
  onOpenFilter?: (filter: LeadsFilter) => void;
  onPage?: (direction: "next" | "previous") => void;
  /** A row's button, or its business link (which reviews the lead), was pressed. */
  onRow?: (id: string, action: LeadRowAction) => void;
  /** "Add lead" was pressed. */
  onAddLead?: () => void;
  /** "Find prospects" was pressed. */
  onFindProspects?: () => void;
};

const STAGES: readonly LeadStageId[] = [
  "all",
  "notContacted",
  "offerSent",
  "saidBuildIt",
  "previewSent",
  "withEntrepreneur",
  "paying",
  "lost",
];

const STAGE_TONE: Record<Exclude<LeadStageId, "all">, BadgeTone> = {
  notContacted: "neutral",
  offerSent: "info",
  saidBuildIt: "success",
  previewSent: "info",
  withEntrepreneur: "attention",
  paying: "success",
  lost: "neutral",
};

const WHATSAPP_TONE: Record<LeadWhatsappStatus, BadgeTone> = {
  replied: "success",
  sent: "success",
  inBatch: "info",
  optedOut: "danger",
};

const TABS = ["discover", "campaigns", "leads"] as const;

const COLUMNS: readonly TableColumn[] = [
  { key: "business", header: t("leadsList.columns.business") },
  { key: "contact", header: t("leadsList.columns.contact") },
  { key: "stage", header: t("leadsList.columns.stage") },
  { key: "planMonth", header: t("leadsList.columns.planMonth") },
  { key: "whatsapp", header: t("leadsList.columns.whatsapp") },
  { key: "nextStep", header: t("leadsList.columns.nextStep") },
  // The board draws no heading over the row buttons.
  { key: "action", header: "", align: "right", hideHeader: true },
];

// The board's own frame: a 960 high box (the library AdminShell fills the window instead), the nav, then the page.
const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  minHeight: 960,
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const MAIN: CSSProperties = {
  flex: "999 1 560px",
  minWidth: 0,
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-layout-admin-page-gap)",
  padding: "var(--ss-layout-admin-page-padding)",
  background: "var(--ss-color-page)",
};
const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};
const BUSINESS: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
  textDecoration: "none",
  color: "inherit",
};
// The board's badge is a plain inline span, which sits a pixel lower in its cell than the library's inline-flex one.
const BADGE: CSSProperties = { position: "relative", top: 1 };
const CHIPS: CSSProperties = {
  ...ROW,
  margin: 0,
  padding: 0,
  minWidth: 0,
  border: 0,
};
const BLOCK: CSSProperties = { display: "block" };
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const PLACE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const PAGER: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};

const number = new Intl.NumberFormat("en-US");

function BusinessCell({
  row,
  onRow,
}: {
  row: LeadRowVm;
  onRow?: LeadsListScreenProps["onRow"];
}) {
  return (
    <a
      href={`#lead/${row.id}`}
      style={BUSINESS}
      onClick={(event) => {
        if (!isPlainLeftClick(event)) return;
        event.preventDefault();
        onRow?.(row.id, "review");
      }}
    >
      <Avatar initials={row.initials} size={36} shape="square" />
      <span style={BLOCK}>
        <span style={NAME}>{row.name}</span>
        <span style={PLACE}>{row.location}</span>
      </span>
    </a>
  );
}

function rowOf(
  row: LeadRowVm,
  onRow?: LeadsListScreenProps["onRow"],
): { id: string; cells: Record<string, ReactNode> } {
  return {
    id: row.id,
    cells: {
      business: <BusinessCell row={row} onRow={onRow} />,
      contact: row.contactName
        ? t("leadsList.contact", { name: row.contactName, phone: row.phone })
        : row.phone,
      stage: (
        <span style={BADGE}>
          <Badge tone={STAGE_TONE[row.stage]}>
            {t(`leadsList.stages.${row.stage}`)}
          </Badge>
        </span>
      ),
      planMonth:
        row.planMonth === null
          ? t("leadsList.planMonthNone")
          : t("leadsList.planMonth", { amount: number.format(row.planMonth) }),
      whatsapp:
        row.whatsapp === null ? (
          t("leadsList.nextStepNone")
        ) : (
          <span style={BADGE}>
            <Badge tone={WHATSAPP_TONE[row.whatsapp]}>
              {t(`leadsList.whatsapp.${row.whatsapp}`)}
            </Badge>
          </span>
        ),
      nextStep: row.nextStep ?? t("leadsList.nextStepNone"),
      action: (
        <Button
          size="admin-34"
          variant="secondary"
          onClick={() => onRow?.(row.id, row.action)}
        >
          {t(`leadsList.actions.${row.action}`)}
        </Button>
      ),
    },
  };
}

/** The Leads tab of Lead discovery: stage chips, search and filters, and the page of leads with its pager. */
export function LeadsListScreen({
  vm,
  onTab,
  onFilter,
  onSearch,
  onOpenFilter,
  onPage,
  onRow,
  onAddLead,
  onFindProspects,
}: LeadsListScreenProps) {
  // What is typed shows at once; when the VM's search text changes (a refetch, a reset) it replaces what was typed.
  const [search, setSearch] = useState(vm.search);
  const [seenSearch, setSeenSearch] = useState(vm.search);
  if (vm.search !== seenSearch) {
    setSeenSearch(vm.search);
    setSearch(vm.search);
  }
  const { page } = vm;
  return (
    <div style={ROOT}>
      <AdminNav active="leads" counts={{ needs: vm.needsAPerson }} />
      <main style={MAIN}>
        <div
          style={{
            ...ROW,
            gap: "var(--ss-space-16)",
            justifyContent: "space-between",
          }}
        >
          <div style={{ ...ROW, gap: "var(--ss-space-12)" }}>
            <PageTitle surface="admin">{t("leadsList.title")}</PageTitle>
          </div>
          <div
            style={{ ...ROW, alignItems: "stretch", gap: "var(--ss-space-10)" }}
          >
            <Button
              size="admin-34"
              variant="secondary"
              href="#add-lead"
              onClick={(event) => {
                if (!isPlainLeftClick(event)) return;
                event.preventDefault();
                onAddLead?.();
              }}
            >
              {t("leadsList.addLead")}
            </Button>
            <Button
              size="admin-40"
              href="#find-prospects"
              onClick={(event) => {
                if (!isPlainLeftClick(event)) return;
                event.preventDefault();
                onFindProspects?.();
              }}
            >
              {t("leadsList.findProspects")}
            </Button>
          </div>
        </div>
        <div style={{ marginTop: -8 }}>
          <UnderlineTabs
            label={t("leadsList.tabs.label")}
            active="leads"
            items={TABS.map((id) => ({
              id,
              label: t(`leadsList.tabs.${id}`),
              href: `#${id}`,
            }))}
            onNavigate={(id, event) => {
              event.preventDefault();
              onTab?.(id as LeadsListTab);
            }}
          />
        </div>
        <fieldset aria-label={t("leadsList.stagesLabel")} style={CHIPS}>
          {STAGES.map((stage) => (
            <FilterChip
              key={stage}
              label={t(`leadsList.stages.${stage}`)}
              count={number.format(vm.stageCounts[stage])}
              selected={stage === vm.stage}
              onChange={() => onFilter?.(stage)}
            />
          ))}
        </fieldset>
        <Card variant="section">
          <div style={ROW}>
            <div style={{ flex: "1 1 240px" }}>
              <SearchField
                ariaLabel={t("leadsList.search")}
                placeholder={t("leadsList.search")}
                value={search}
                onChange={(value) => {
                  setSearch(value);
                  onSearch?.(value);
                }}
              />
            </div>
            <DropdownTrigger onClick={() => onOpenFilter?.("whatsapp")}>
              {vm.filters.whatsapp ?? t("leadsList.filters.anyWhatsapp")}
            </DropdownTrigger>
            <DropdownTrigger onClick={() => onOpenFilter?.("campaign")}>
              {vm.filters.campaign ?? t("leadsList.filters.anyCampaign")}
            </DropdownTrigger>
            <DropdownTrigger onClick={() => onOpenFilter?.("location")}>
              {vm.filters.location ?? t("leadsList.filters.anyLocation")}
            </DropdownTrigger>
          </div>
          <Table
            label={t("leadsList.table.label")}
            columns={COLUMNS}
            rows={vm.rows.map((row) => rowOf(row, onRow))}
          />
          <div style={PAGER}>
            <span>
              {t("leadsList.pager.range", {
                from: number.format(page.from),
                to: number.format(page.to),
                total: number.format(page.total),
              })}
            </span>
            <div style={{ display: "flex", gap: "var(--ss-space-8)" }}>
              <Button
                size="admin-34"
                variant="secondary"
                disabled={!page.hasPrevious}
                onClick={() => onPage?.("previous")}
              >
                {t("leadsList.pager.previous")}
              </Button>
              <Button
                size="admin-34"
                variant="secondary"
                disabled={!page.hasNext}
                onClick={() => onPage?.("next")}
              >
                {t("leadsList.pager.next")}
              </Button>
            </div>
          </div>
        </Card>
      </main>
    </div>
  );
}
