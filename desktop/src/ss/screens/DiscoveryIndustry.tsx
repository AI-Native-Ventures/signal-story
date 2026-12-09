import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  Breadcrumb,
  Button,
  ChoicePill,
  MediaCard,
  PageTitle,
  SearchField,
  SpritePhoto,
  isPlainLeftClick,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useState } from "react";
import type { BusinessTypeCard, IndustryVm } from "./DiscoveryIndustry.vm.ts";

// admin/Industry: the admin shell, a header card, sector chips with a search box, the business type cards and a dark
// bottom line that counts the selection. The header card and the bottom line have no library component (the header
// is a row with a picture, the section Card is a column; the dark Card has other padding and radius), so they are
// built from tokens and literal layout sizes here. Everything else is a library component.
const HEADER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  overflow: "hidden",
  borderRadius: "var(--ss-radius-16)",
  border: "var(--ss-border-hairline)",
  background: "var(--ss-color-surface)",
  padding: "var(--ss-layout-admin-card-padding)",
};
const HEADER_PHOTO: CSSProperties = {
  flex: "1 1 320px",
  maxWidth: 420,
  height: 190,
  overflow: "hidden",
  background: "var(--ss-color-fill)",
};
const HEADER_TEXT: CSSProperties = {
  flex: "2 1 420px",
  boxSizing: "border-box",
  padding: "var(--ss-space-24) var(--ss-space-28)",
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "var(--ss-space-8)",
};
// The board's 15 over 22 muted paragraph is the phone body-sm role (the only token with those numbers).
const BLURB: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};
const COUNTS: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
};
const CHIPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const GRID: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-12)",
};
// A grid cell of one column: the card inside stretches to the height of its row, as the board's cards do.
const CELL: CSSProperties = {
  flex: "1 1 250px",
  minWidth: 0,
  display: "grid",
};
const FILLER: CSSProperties = { flex: "1 1 250px", minWidth: 0 };
const EMPTY: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-admin-body-size)",
  color: "var(--ss-color-muted)",
};
const BAR: CSSProperties = {
  ...ROW,
  padding: "var(--ss-space-14) var(--ss-space-18)",
  borderRadius: "var(--ss-radius-14)",
  background: "var(--ss-color-ink)",
  color: "var(--ss-color-surface)",
};
const BAR_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const BAR_ACTIONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-10)",
};
const FILLERS = 3;

export type DiscoveryIndustryScreenProps = {
  vm: IndustryVm;
  /** A card's Select button was pressed; `selected` is the new state. */
  onToggleType?: (id: string, selected: boolean) => void;
  /**
   * "Details" was followed on a card. When given, a plain click is handled here and the link's own address is not
   * followed (so a router and the browser never both navigate); a Cmd or Ctrl click still opens a new tab.
   */
  onDetails?: (id: string) => void;
  /** "View selection": the ids counted in the bottom line (picked here, then those picked on other industry pages). */
  onViewSelection?: (ids: string[]) => void;
  /** "Find prospects": the same ids as the bottom line counts. */
  onFind?: (ids: string[]) => void;
};

/** What the screen holds on top of its view model. It starts again whenever the view model's content changes. */
type Local = {
  signature: string;
  sector: string | null;
  search: string;
  picked: ReadonlySet<string>;
};

const initial = (vm: IndustryVm, signature: string): Local => ({
  signature,
  sector: null,
  search: "",
  picked: new Set(vm.types.filter((c) => c.selected).map((c) => c.id)),
});

/** A click on a link-button that the page handles itself: plain clicks only, so Cmd and Ctrl keep opening new tabs. */
const handle = (action: () => void) => (event: MouseEvent<HTMLElement>) => {
  if (!isPlainLeftClick(event)) return;
  event.preventDefault();
  action();
};

/** Discovery: one industry. Sector chips and search narrow the cards; the bottom line counts what is selected. */
export function DiscoveryIndustryScreen({
  vm,
  onToggleType,
  onDetails,
  onViewSelection,
  onFind,
}: DiscoveryIndustryScreenProps) {
  // Derived from the view model: a new view model (other content) starts the selection, filter and search again, so
  // no id that left the screen can be sent. The same content passed again (a new object) changes nothing.
  const signature = JSON.stringify(vm);
  const [state, setState] = useState(() => initial(vm, signature));
  let local = state;
  if (state.signature !== signature) {
    local = initial(vm, signature);
    setState(local);
  }
  const { sector, search, picked } = local;
  const setSector = (next: string | null) =>
    setState({ ...local, sector: next });
  const setSearch = (next: string) => setState({ ...local, search: next });

  const toggle = (id: string) => {
    const next = new Set(picked);
    const selected = !next.delete(id);
    if (selected) next.add(id);
    setState({ ...local, picked: next });
    onToggleType?.(id, selected);
  };

  const needle = search.trim().toLowerCase();
  const shown = vm.types.filter(
    (c) =>
      (sector === null || c.sector === sector) &&
      (needle === "" ||
        `${c.name} ${c.examples}`.toLowerCase().includes(needle)),
  );
  // The bottom line, "View selection" and "Find prospects" all read this one list: picked here, then picked elsewhere.
  const selection = [
    ...vm.types.filter((c) => picked.has(c.id)),
    ...vm.alsoSelected,
  ];
  const names = selection.map((c) => c.name);
  const ids = selection.map((c) => c.id);

  const card = (c: BusinessTypeCard) => (
    <div key={c.id} style={CELL}>
      <MediaCard
        photo={
          c.photo ? <SpritePhoto sheet="businessTypes" cell={c.photo} /> : null
        }
        eyebrow={c.sector}
        title={c.name}
        subtitle={c.examples === "" ? " " : c.examples}
        selected={picked.has(c.id)}
        onSelect={() => toggle(c.id)}
        detailsHref={`#type/${c.id}`}
        onDetails={
          onDetails
            ? (event) => {
                event.preventDefault();
                onDetails(c.id);
              }
            : undefined
        }
      />
    </div>
  );

  return (
    <AdminShell nav={<AdminNav active="leads" counts={{ needs: 5 }} />}>
      <Breadcrumb
        items={[
          { label: t("industry.breadcrumb"), href: "#leads" },
          { label: vm.name },
        ]}
      />
      <section style={HEADER}>
        <div style={HEADER_PHOTO}>
          <SpritePhoto sheet="industries" cell={vm.photo} />
        </div>
        <div style={HEADER_TEXT}>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: "var(--ss-space-10)",
            }}
          >
            <PageTitle surface="admin">{vm.name}</PageTitle>
            {vm.fitsNow ? (
              <Badge tone="success" size="small" onWhite>
                {t("industry.fitsNow")}
              </Badge>
            ) : null}
          </div>
          <span style={BLURB}>{vm.blurb}</span>
          <span style={COUNTS}>
            {t("industry.counts", {
              sectors: vm.sectors.length,
              types: vm.types.length,
            })}
          </span>
        </div>
      </section>
      <div style={ROW}>
        {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings its own border and padding; the library groups the same way */}
        <div
          role="group"
          aria-label={t("industry.sectors.label")}
          style={CHIPS}
        >
          <ChoicePill
            surface="admin"
            selected={sector === null}
            onChange={() => setSector(null)}
          >
            {t("industry.sectors.all")}
          </ChoicePill>
          {vm.sectors.map((name) => (
            <ChoicePill
              key={name}
              surface="admin"
              selected={sector === name}
              onChange={() => setSector(name)}
            >
              {name}
            </ChoicePill>
          ))}
        </div>
        <SearchField
          ariaLabel={t("industry.search")}
          placeholder={t("industry.search")}
          size={38}
          inputWidth={180}
          value={search}
          onChange={setSearch}
        />
      </div>
      <div style={GRID}>
        {shown.map(card)}
        {Array.from({ length: FILLERS }, (_, n) => (
          // The board pads the last row with empty cells so the cards keep their width.
          // biome-ignore lint/suspicious/noArrayIndexKey: fixed, never reordered
          <div key={n} style={FILLER} aria-hidden="true" />
        ))}
      </div>
      {shown.length === 0 ? <p style={EMPTY}>{t("industry.empty")}</p> : null}
      {names.length > 0 ? (
        <div style={BAR} role="status" data-testid="selection-bar">
          <span style={BAR_TEXT}>
            <b>
              {names.length === 1
                ? t("industry.selection.one")
                : t("industry.selection.many", { count: names.length })}
            </b>{" "}
            {names.join(", ")}
          </span>
          <div style={BAR_ACTIONS}>
            <Button
              size="admin-40"
              variant="onDark"
              href="#selection"
              onClick={
                onViewSelection ? handle(() => onViewSelection(ids)) : undefined
              }
            >
              {t("industry.selection.view")}
            </Button>
            <Button
              size="admin-40"
              href="#campaign"
              onClick={onFind ? handle(() => onFind(ids)) : undefined}
            >
              {t("industry.selection.find")}
            </Button>
          </div>
        </div>
      ) : null}
    </AdminShell>
  );
}
