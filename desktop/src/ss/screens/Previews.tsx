import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  Button,
  isPlainLeftClick,
  Lane,
  type LaneDot,
  PageTitle,
  QueueCard,
  StatTile,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type {
  PreviewGroupKey,
  PreviewRowVm,
  PreviewsVm,
} from "./Previews.vm.ts";

// admin/Previews: where every preview stands, in columns. All library components (Lane, QueueCard, StatTile, Badge,
// Button); the rows and wraps below are layout only. Scanned by scripts/ss-screen-rules.mjs.

export type PreviewsScreenProps = {
  vm: PreviewsVm;
  /** "Check a random preview" was pressed. */
  onRandom?: () => void;
  /** A preview row was opened (click, or Enter on the focused row). */
  onOpen?: (id: string) => void;
};

const HEADER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const TILES: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const TILE_SLOT: CSSProperties = {
  flex: "1 1 200px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const LANES: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-12)",
  alignItems: "flex-start",
};
// The board gives each column 200 of content plus 12 of padding either side (content-box): 224 in all, so five do not
// fit a 1440 page and the sixth wraps. The library lane is border-box, so the slot is that 224.
const LANE_SLOT: CSSProperties = {
  flex: "1 1 224px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};

const GROUP_DOT: Record<PreviewGroupKey, LaneDot> = {
  building: "info",
  held_back: "danger",
  sent_not_opened: "neutral",
  opened: "success",
  change_asked: "accent",
  with_entrepreneur: "person",
};

/**
 * A link click the screen handles itself; a Cmd or Ctrl click is left to the browser. With no callback wired there is
 * no handler at all, so the link still goes to its href and a missing wire is not hidden behind a dead click.
 */
function handle(action: (() => void) | undefined) {
  if (!action) return undefined;
  return (event: MouseEvent<HTMLElement>) => {
    if (!isPlainLeftClick(event)) return;
    event.preventDefault();
    action();
  };
}

function RowFooter({ row }: { row: PreviewRowVm }) {
  return (
    <>
      <span>{row.note}</span>
      {row.badge ? (
        <Badge tone={row.badge.tone}>{row.badge.label}</Badge>
      ) : null}
    </>
  );
}

/** The Previews board: four numbers, then one column per stage a preview moves through. */
export function PreviewsScreen({ vm, onRandom, onOpen }: PreviewsScreenProps) {
  const { stats } = vm;
  return (
    <AdminShell
      nav={<AdminNav active="previews" counts={{ needs: vm.needsAPerson }} />}
    >
      <div style={HEADER}>
        <PageTitle surface="admin">{t("previews.title")}</PageTitle>
        <div style={ACTIONS}>
          <Button
            size="admin-40"
            href="#previews/random"
            onClick={handle(onRandom)}
          >
            {t("previews.random")}
          </Button>
        </div>
      </div>
      <div style={TILES}>
        <div style={TILE_SLOT}>
          <StatTile label={t("previews.stats.built")} value={stats.built} />
        </div>
        <div style={TILE_SLOT}>
          <StatTile label={t("previews.stats.opened")} value={stats.opened} />
        </div>
        <div style={TILE_SLOT}>
          <StatTile
            label={t("previews.stats.paidAfterOpening")}
            value={stats.paidAfterOpening}
          />
        </div>
        <div style={TILE_SLOT}>
          <StatTile
            label={t("previews.stats.heldBack")}
            value={stats.heldBack}
          />
        </div>
      </div>
      <div style={LANES}>
        {vm.groups
          .filter((group) => group.count > 0)
          .map((group) => (
            <div key={group.key} style={LANE_SLOT}>
              <Lane
                title={t(`previews.group.${group.key}`)}
                count={group.count}
                dot={GROUP_DOT[group.key]}
              >
                {group.rows.map((row) => (
                  <QueueCard
                    key={row.id}
                    href={`#previews/${row.id}`}
                    onClick={handle(onOpen && (() => onOpen(row.id)))}
                    title={row.name}
                    subtitle={row.sub}
                    footer={<RowFooter row={row} />}
                  />
                ))}
              </Lane>
            </div>
          ))}
      </div>
    </AdminShell>
  );
}
