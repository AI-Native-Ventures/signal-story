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
import { type CSSProperties, useEffect, useState } from "react";
import type {
  CampaignFilter,
  CampaignProspect,
  CampaignTab,
  CampaignVm,
} from "./Campaign.vm.ts";

// admin/Campaign: one campaign of Lead discovery. Everything is a library component; the page-specific arrangements
// below (the header row, the figures card, the fit cell) are built from tokens and literal layout sizes. Scanned by
// tools/pixel/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type CampaignScreenProps = {
  vm: CampaignVm;
  /** A page tab was opened: Prospects, Search and budget, Conversation. */
  onTab?: (tab: CampaignTab) => void;
  /**
   * The ticked rows changed: a tick, Clear selection, select all, or ids dropped because their rows left the page.
   * The ids are in list order and always rows that are on screen.
   */
  onSelect?: (ids: string[]) => void;
  /** A "Picked search tags" pill was pressed. */
  onPill?: (tag: string) => void;
  /** The sort button ("Best fit") was pressed. */
  onSort?: () => void;
  /** The Export button was pressed. */
  onExport?: () => void;
  /** Accept these prospects as leads. Called once per press with the ticked ids. */
  onAccept?: (ids: string[]) => void;
  onPause?: () => void;
  /** Resume a paused search. */
  onResume?: () => void;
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
// A fieldset names a group of controls; reset to a plain wrapping flex row so it draws like the board's div.
const FIELDSET: CSSProperties = {
  ...WRAP,
  minWidth: 0,
  margin: 0,
  padding: 0,
  border: 0,
};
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
  complete: "neutral",
  cancelled: "neutral",
};
const FILTERS: readonly CampaignFilter[] = [
  "all",
  "strong",
  "accepted",
  "pending",
];
const TABS: readonly CampaignTab[] = ["prospects", "search", "conversation"];

/**
 * Local state that follows its source: it starts as the view model's value and takes the user's changes, but when the
 * view model's value changes (a new page, a filter set elsewhere) it is replaced, never left stale.
 */
function useSynced<T>(source: T): [T, (value: T) => void] {
  const [state, setState] = useState({ source, value: source });
  const set = (value: T) => setState({ source, value });
  if (!Object.is(state.source, source)) {
    setState({ source, value: source });
    return [source, set];
  }
  return [state.value, set];
}

function Tags({ prospect }: { prospect: CampaignProspect }) {
  const labels = [
    ...prospect.tags,
    ...(prospect.website ? [t(`campaign.website.${prospect.website}`)] : []),
  ];
  if (labels.length === 0) return null;
  // A real list, drawn as the board does: badges set inline with a space between them.
  return (
    <ul
      aria-label={t("campaign.tags.label", { name: prospect.name })}
      style={{
        display: "block",
        margin: 0,
        marginTop: "var(--ss-space-4)",
        padding: 0,
        listStyle: "none",
      }}
    >
      {labels.map((label, i) => (
        <li key={label} style={{ display: "inline" }}>
          {i > 0 ? " " : null}
          <Badge tone="neutral">{label}</Badge>
        </li>
      ))}
    </ul>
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
  onPill,
  onSort,
  onExport,
  onAccept,
  onPause,
  onResume,
  onCancel,
  onWiden,
  onNewWithThese,
  onFilter,
}: CampaignScreenProps) {
  const [filter, setFilter] = useSynced(vm.filter);
  const [query, setQuery] = useSynced(vm.query);
  const [confirming, setConfirming] = useState(false);
  // The ticked ids start as the view model's `selectedIds` and are replaced whenever that list changes (compared by
  // content, so a new array with the same ids does not wipe the admin's ticks).
  const seedKey = vm.selectedIds.join("\n");
  const [seeded, setSeeded] = useState({ seedKey, ids: vm.selectedIds });
  if (seeded.seedKey !== seedKey) setSeeded({ seedKey, ids: vm.selectedIds });
  const ticked = seeded.seedKey === seedKey ? seeded.ids : vm.selectedIds;
  const ids = vm.rows.map((row) => row.id);
  // The selection is only ever what is on screen. When the rows change (a filter, a page, a search), ids that left
  // are dropped, so the bar never counts, and Accept never emits, a business the admin cannot see.
  const selected = ids.filter((id) => ticked.includes(id));
  const dropped = selected.length !== ticked.length;
  // The parent is told after the render that the selection shrank, and the dropped ids leave the state for good.
  useEffect(() => {
    if (!dropped) return;
    setSeeded({ seedKey, ids: selected });
    onSelect?.(selected);
  }, [dropped, selected, seedKey, onSelect]);

  const choose = (next: string[]) => {
    const ordered = ids.filter((id) => next.includes(id));
    setSeeded({ seedKey, ids: ordered });
    onSelect?.(ordered);
  };
  const toggle = (id: string, on: boolean) =>
    choose(on ? [...selected, id] : selected.filter((s) => s !== id));
  const allOn = ids.length > 0 && ids.every((id) => selected.includes(id));
  const open = vm.state === "finding" || vm.state === "paused";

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
      // The board draws no heading over the row links. The name is an aria-label on an empty image-role span, so
      // the column has an accessible name and no visible or readable text (the copy check reads sr-only text).
      header: <span role="img" aria-label={t("campaign.col.actions")} />,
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
          {open ? (
            <Button
              size="admin-34"
              variant="secondary"
              onClick={() => setConfirming(true)}
            >
              {t("campaign.cancelSearch")}
            </Button>
          ) : null}
          {vm.state === "finding" ? (
            <Button size="admin-40" onClick={() => onPause?.()}>
              {t("campaign.pause")}
            </Button>
          ) : null}
          {vm.state === "paused" ? (
            <Button size="admin-40" onClick={() => onResume?.()}>
              {t("campaign.resume")}
            </Button>
          ) : null}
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
                  onChange={() => onPill?.(tag)}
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
          <fieldset aria-label={t("campaign.filter.label")} style={FIELDSET}>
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
          </fieldset>
          <div style={WRAP}>
            <SearchField
              ariaLabel={t("campaign.search.label")}
              placeholder={t("campaign.search.placeholder")}
              value={query}
              onChange={setQuery}
              inputWidth={150}
            />
            <DropdownTrigger onClick={() => onSort?.()}>
              {t("campaign.sort")}
            </DropdownTrigger>
            <DropdownTrigger onClick={() => onExport?.()}>
              {t("campaign.export")}
            </DropdownTrigger>
          </div>
        </div>

        {/* The bar frame is always mounted so the count, an always-present status region, is announced when it
            changes. With nothing ticked the frame is out of the flow (no box, no gap) and the status is empty. */}
        <div style={selected.length > 0 ? BAR : { position: "absolute" }}>
          <span
            role="status"
            style={{
              fontSize: "var(--ss-type-admin-label-size)",
              fontWeight: "var(--ss-type-admin-label-weight)",
            }}
          >
            {selected.length === 0
              ? ""
              : selected.length === 1
                ? t("campaign.selection.one")
                : t("campaign.selection.count", { count: selected.length })}
          </span>
          {selected.length > 0 ? (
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
          ) : null}
        </div>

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
