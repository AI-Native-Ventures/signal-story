import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  type BadgeTone,
  Breadcrumb,
  Button,
  Card,
  Checkbox,
  ChoicePill,
  DropdownTrigger,
  FilterChip,
  Modal,
  PageTitle,
  Panel,
  ProgressBar,
  SearchField,
  Table,
  type TableColumn,
  TextLink,
  UnderlineTabs,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import type {
  CampaignFilter,
  CampaignProspect,
  CampaignTab,
  CampaignVm,
} from "./Campaign.vm.ts";

// admin/Campaign: one campaign of Lead discovery. Everything is a library component; the page-specific arrangements
// below (the header row, the figures card, the fit cell) are built from tokens and literal layout sizes. Scanned by
// scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type CampaignScreenProps = {
  vm: CampaignVm;
  /** A page tab was opened: Prospects, Search and budget, Conversation. */
  onTab?: (tab: CampaignTab) => void;
  /** The ticked rows changed. The ids are in list order. */
  onSelect?: (ids: string[]) => void;
  /** Accept these prospects as leads. Called once per press with the ticked ids. */
  onAccept?: (ids: string[]) => void;
  onPause?: () => void;
  /** Called only after the admin confirms in the dialog. */
  onCancel?: () => void;
  /** The admin picked a tag to widen the search with. */
  onWiden?: (tag: string) => void;
  /** "New campaign with these": start a search from the widen tags. */
  onNewWithThese?: (tags: string[]) => void;
  /** A slice of the list was picked. */
  onFilter?: (filter: CampaignFilter) => void;
};

const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const WRAP: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};
// A box in a table cell: a bare button sits 1px higher than the board's inline box, so the box is wrapped.
const INLINE: CSSProperties = { display: "inline-flex" };
// The board's button groups are plain flex rows: fixed-height buttons stay at the top of the row.
const TOP: CSSProperties = { alignItems: "flex-start" };
const COLUMN: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
};
const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-strong-size)",
  fontWeight: "var(--ss-type-admin-meta-strong-weight)",
  color: "var(--ss-color-muted)",
};
const STAT: CSSProperties = {
  fontSize: "var(--ss-type-stat-size)",
  lineHeight: "var(--ss-type-stat-line-height)",
  fontWeight: "var(--ss-type-stat-weight)",
};
const STAT_OF: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
  color: "var(--ss-color-muted)",
};
const BUDGET: CSSProperties = {
  fontSize: "var(--ss-type-stat-sm-size)",
  fontWeight: "var(--ss-type-stat-sm-weight)",
};
// The selection bar. Notice (attention, row) draws the same box but also carries a hidden "Heads up" word that the
// copy check would read as extra text on this board, so the bar is arranged here from the same tokens.
const BAR: CSSProperties = {
  ...ROW,
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-12) var(--ss-space-14)",
  borderRadius: "var(--ss-radius-12)",
  background: "var(--ss-color-accent-tint)",
  border: "var(--ss-border-attention-tint)",
};
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const FIT_NUMBER: CSSProperties = {
  width: 28,
  fontSize: "var(--ss-type-phone-body-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const BAND: CSSProperties = {
  fontSize: "var(--ss-type-admin-chip-size)",
  fontWeight: "var(--ss-type-admin-chip-weight)",
  color: "var(--ss-color-muted)",
};
const RANGE: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};
const WIDEN_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const STATE_TONE: Record<CampaignVm["state"], BadgeTone> = {
  finding: "success",
  paused: "attention",
  done: "neutral",
  cancelled: "neutral",
};
const FILTERS: readonly CampaignFilter[] = [
  "all",
  "strong",
  "accepted",
  "pending",
];
const TABS: readonly CampaignTab[] = ["prospects", "search", "conversation"];

function Tags({ prospect }: { prospect: CampaignProspect }) {
  const labels = [
    ...prospect.tags,
    ...(prospect.website ? [t(`campaign.website.${prospect.website}`)] : []),
  ];
  if (labels.length === 0) return null;
  return (
    <span style={{ display: "block", marginTop: "var(--ss-space-4)" }}>
      {labels.map((label, i) => (
        <span key={label}>
          {i > 0 ? " " : null}
          <Badge tone="neutral">{label}</Badge>
        </span>
      ))}
    </span>
  );
}

function Fit({ prospect }: { prospect: CampaignProspect }) {
  // The band is the server's call: the screen draws what the view model says and never reads it off the number.
  const band = t(`campaign.band.${prospect.band}`);
  return (
    <div
      style={{
        display: "flex",
        alignItems: "center",
        gap: "var(--ss-space-10)",
      }}
    >
      <span style={FIT_NUMBER}>{prospect.fit}</span>
      <ProgressBar
        value={prospect.fit}
        label={`${prospect.fit}, ${band}`}
        tone={prospect.band === "strong" ? "accent" : "muted"}
        width={70}
      />
      <span style={BAND}>{band}</span>
    </div>
  );
}

/** The campaign page: figures, the prospect list with its selection bar, and the widen-this-search strip. */
export function CampaignScreen({
  vm,
  onTab,
  onSelect,
  onAccept,
  onPause,
  onCancel,
  onWiden,
  onNewWithThese,
  onFilter,
}: CampaignScreenProps) {
  const [selected, setSelected] = useState<string[]>(vm.selectedIds);
  const [filter, setFilter] = useState<CampaignFilter>(vm.filter);
  const [query, setQuery] = useState(vm.query);
  const [confirming, setConfirming] = useState(false);
  const ids = vm.rows.map((row) => row.id);

  const choose = (next: string[]) => {
    const ordered = ids.filter((id) => next.includes(id));
    setSelected(ordered);
    onSelect?.(ordered);
  };
  const toggle = (id: string, on: boolean) =>
    choose(on ? [...selected, id] : selected.filter((s) => s !== id));
  const allOn = ids.length > 0 && ids.every((id) => selected.includes(id));

  const columns: TableColumn[] = [
    {
      key: "select",
      // The wrapper gives the header cell the baseline the board's box has (a bare button sits 1px higher).
      header: (
        <span style={INLINE}>
          <Checkbox
            surface="admin"
            label={t("campaign.selectAll")}
            checked={allOn}
            onChange={(on) => choose(on ? ids : [])}
          />
        </span>
      ),
    },
    { key: "business", header: t("campaign.col.business") },
    { key: "location", header: t("campaign.col.location") },
    { key: "fit", header: t("campaign.col.fit") },
    { key: "status", header: t("campaign.col.status") },
    {
      key: "open",
      // The board draws no heading over the row links. An empty heading keeps the copy equal to the board.
      header: "",
      align: "right",
    },
  ];
  const rows = vm.rows.map((row) => ({
    id: row.id,
    cells: {
      select: (
        <span style={INLINE}>
          <Checkbox
            surface="admin"
            label={t("campaign.selectRow", { name: row.name })}
            checked={selected.includes(row.id)}
            onChange={(on) => toggle(row.id, on)}
          />
        </span>
      ),
      business: (
        <>
          <span style={NAME}>{row.name}</span>
          <Tags prospect={row} />
        </>
      ),
      location: row.location,
      fit: <Fit prospect={row} />,
      status: (
        <Badge tone={row.status === "accepted" ? "success" : "attention"}>
          {t(`campaign.status.${row.status}`)}
        </Badge>
      ),
      open: <TextLink href="#profile">{t("campaign.open")}</TextLink>,
    },
  }));

  return (
    <AdminShell
      nav={<AdminNav active="leads" counts={{ needs: vm.needsCount }} />}
    >
      <Breadcrumb
        items={[
          { label: t("campaign.breadcrumb.discovery"), href: "#leads" },
          { label: t("campaign.breadcrumb.campaigns"), href: "#campaigns" },
        ]}
      />
      <div style={ROW}>
        <div style={{ ...WRAP, gap: "var(--ss-space-12)" }}>
          <PageTitle surface="admin">{vm.title}</PageTitle>
          <Badge tone={STATE_TONE[vm.state]}>
            {t(`campaign.state.${vm.state}`)}
          </Badge>
        </div>
        <div
          style={{
            ...WRAP,
            alignItems: "flex-start",
            gap: "var(--ss-space-10)",
          }}
        >
          <Button size="admin-34" variant="secondary" href="#new-search">
            {t("campaign.newSearch")}
          </Button>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => setConfirming(true)}
          >
            {t("campaign.cancelSearch")}
          </Button>
          <Button size="admin-40" onClick={() => onPause?.()}>
            {t("campaign.pause")}
          </Button>
        </div>
      </div>

      <Card>
        <div style={{ ...WRAP, gap: "var(--ss-space-24)" }}>
          <div
            style={{
              ...COLUMN,
              flex: "2 1 320px",
              gap: "var(--ss-space-8)",
            }}
          >
            <span style={LABEL}>{t("campaign.found.label")}</span>
            <span style={STAT}>
              {vm.found}{" "}
              <span style={STAT_OF}>
                {t("campaign.found.of", { goal: vm.goal })}
              </span>
            </span>
            <ProgressBar
              value={vm.found}
              max={vm.goal}
              label={`${t("campaign.found.label")}: ${vm.found} ${t("campaign.found.of", { goal: vm.goal })}`}
            />
          </div>
          <div
            style={{
              ...COLUMN,
              flex: "1 1 160px",
              gap: "var(--ss-space-2)",
            }}
          >
            <span style={LABEL}>{t("campaign.budget.label")}</span>
            <span style={BUDGET}>
              {t("campaign.budget.line", {
                spent: vm.budget.spent,
                cap: vm.budget.cap,
              })}
            </span>
          </div>
          <div
            style={{
              ...COLUMN,
              flex: "2 1 280px",
              gap: "var(--ss-space-8)",
            }}
          >
            <span style={LABEL}>{t("campaign.searchTags")}</span>
            <div style={{ ...WRAP, gap: "var(--ss-space-6)" }}>
              {vm.searchTags.map((tag) => (
                <ChoicePill
                  key={tag}
                  surface="admin"
                  selected={false}
                  onChange={() => {}}
                >
                  {tag}
                </ChoicePill>
              ))}
            </div>
          </div>
        </div>
      </Card>

      <UnderlineTabs
        label={t("campaign.tabs.label")}
        active={vm.tab}
        items={TABS.map((id) => ({
          id,
          label: t(`campaign.tabs.${id}`),
          href: `#${id}`,
        }))}
        onNavigate={(id, event) => {
          event.preventDefault();
          onTab?.(id as CampaignTab);
        }}
      />

      <Card>
        <div style={{ ...ROW, gap: "var(--ss-space-10)" }}>
          <div style={WRAP}>
            {FILTERS.map((id) => (
              <FilterChip
                key={id}
                label={t(`campaign.filter.${id}`)}
                count={vm.filterCounts[id]}
                selected={filter === id}
                onChange={() => {
                  setFilter(id);
                  onFilter?.(id);
                }}
              />
            ))}
          </div>
          <div style={WRAP}>
            <SearchField
              ariaLabel={t("campaign.search.label")}
              placeholder={t("campaign.search.placeholder")}
              value={query}
              onChange={setQuery}
              inputWidth={150}
            />
            <DropdownTrigger onClick={() => {}}>
              {t("campaign.sort")}
            </DropdownTrigger>
            <DropdownTrigger onClick={() => {}}>
              {t("campaign.export")}
            </DropdownTrigger>
          </div>
        </div>

        {selected.length > 0 ? (
          <div style={BAR}>
            <span
              style={{
                fontSize: "var(--ss-type-admin-label-size)",
                fontWeight: "var(--ss-type-admin-label-weight)",
              }}
            >
              {selected.length === 1
                ? t("campaign.selection.one")
                : t("campaign.selection.count", { count: selected.length })}
            </span>
            <div style={{ ...WRAP, ...TOP }}>
              <Button
                size="admin-34"
                variant="secondary"
                onClick={() => choose([])}
              >
                {t("campaign.selection.clear")}
              </Button>
              <Button size="admin-34" variant="secondary" href="#scout">
                {t("campaign.selection.discuss")}
              </Button>
              <Button size="admin-40" onClick={() => onAccept?.(selected)}>
                {t("campaign.selection.accept")}
              </Button>
            </div>
          </div>
        ) : null}

        <Table
          label={t("campaign.tabs.prospects")}
          columns={columns}
          rows={rows}
        />

        <div style={ROW}>
          <span style={RANGE}>
            {t("campaign.page.range", {
              from: vm.page.from,
              to: vm.page.to,
              total: vm.page.total,
            })}
          </span>
          <div style={WRAP}>
            <Button size="admin-34" variant="secondary" href="#previous">
              {t("campaign.page.previous")}
            </Button>
            <Button size="admin-34" variant="secondary" href="#next">
              {t("campaign.page.next")}
            </Button>
          </div>
        </div>
      </Card>

      <Panel surface="admin" tone="dashed" layout="row">
        <span style={WIDEN_TITLE}>{t("campaign.widen.title")}</span>
        <div style={{ ...WRAP, ...TOP }}>
          {vm.widenTags.map((tag) => (
            <ChoicePill
              key={tag}
              surface="admin"
              selected={false}
              onChange={() => onWiden?.(tag)}
            >
              {tag}
            </ChoicePill>
          ))}
          <Button
            size="admin-34"
            variant="secondary"
            href="#new-campaign"
            onClick={() => onNewWithThese?.(vm.widenTags)}
          >
            {t("campaign.widen.newWith")}
          </Button>
        </div>
      </Panel>

      <Modal
        open={confirming}
        onClose={() => setConfirming(false)}
        title={t("campaign.cancel.title")}
        footer={
          <>
            <Button
              size="admin-36"
              variant="secondary"
              onClick={() => setConfirming(false)}
            >
              {t("campaign.cancel.keep")}
            </Button>
            <Button
              size="admin-36"
              onClick={() => {
                setConfirming(false);
                onCancel?.();
              }}
            >
              {t("campaign.cancel.confirm")}
            </Button>
          </>
        }
      >
        <p style={{ margin: 0 }}>{t("campaign.cancel.body")}</p>
      </Modal>
    </AdminShell>
  );
}
