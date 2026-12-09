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
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import type { BusinessTypeCard, IndustryVm } from "./DiscoveryIndustry.vm.ts";
import { SpritePhoto } from "./SpritePhoto.tsx";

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
  /** "Details" was followed on a card. */
  onDetails?: (id: string) => void;
  /** "View selection": the ids picked on this page. */
  onViewSelection?: (ids: string[]) => void;
  /** "Find prospects": the ids picked on this page. */
  onFind?: (ids: string[]) => void;
};

/** Discovery: one industry. Sector chips and search narrow the cards; the bottom line counts what is selected. */
export function DiscoveryIndustryScreen({
  vm,
  onToggleType,
  onDetails,
  onViewSelection,
  onFind,
}: DiscoveryIndustryScreenProps) {
  const [sector, setSector] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [picked, setPicked] = useState<ReadonlySet<string>>(
    () => new Set(vm.types.filter((c) => c.selected).map((c) => c.id)),
  );

  const toggle = (id: string) => {
    const next = new Set(picked);
    const selected = !next.delete(id);
    if (selected) next.add(id);
    setPicked(next);
    onToggleType?.(id, selected);
  };

  const needle = search.trim().toLowerCase();
  const shown = vm.types.filter(
    (c) =>
      (sector === null || c.sector === sector) &&
      (needle === "" ||
        `${c.name} ${c.examples}`.toLowerCase().includes(needle)),
  );
  const names = [
    ...vm.types.filter((c) => picked.has(c.id)).map((c) => c.name),
    ...vm.alsoSelected.map((c) => c.name),
  ];
  const ids = vm.types.filter((c) => picked.has(c.id)).map((c) => c.id);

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
        onDetails={onDetails ? () => onDetails(c.id) : undefined}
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
              onClick={onViewSelection ? () => onViewSelection(ids) : undefined}
            >
              {t("industry.selection.view")}
            </Button>
            <Button
              size="admin-40"
              href="#campaign"
              onClick={onFind ? () => onFind(ids) : undefined}
            >
              {t("industry.selection.find")}
            </Button>
          </div>
        </div>
      ) : null}
    </AdminShell>
  );
}
