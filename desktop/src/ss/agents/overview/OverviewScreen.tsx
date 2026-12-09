import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  AgentPortrait,
  Button,
  Card,
  CardLink,
  DropdownTrigger,
  Dot,
  type DotTone,
  HairlineRow,
  Icon,
  Modal,
  PageTitle,
  StatTile,
  TextLink,
  isPlainLeftClick,
} from "@signal-story/ui";
import { type CSSProperties, Fragment, type ReactNode, useState } from "react";
import { AgentsSubNav } from "../AgentsSubNav.tsx";
import { AgentTable } from "./AgentTable.tsx";
import { TodayFeed } from "./TodayFeed.tsx";
import {
  type AgentChip,
  type FeedTab,
  type LimitRow,
  type OverviewVm,
  type StripCardVm,
  rands,
} from "./OverviewScreen.vm.ts";

// admin/Agents: the Agents overview. A strip of the seven agents in the order the work moves, four tiles for today, the
// agent table, the Today feed and the limits. Library parts and tokens only; the arrangements below are layout.

const HEAD: CSSProperties = {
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
const STRIP: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
  alignItems: "stretch",
};
const STRIP_CELL: CSSProperties = {
  flex: "1 1 116px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
// The card link pads 12 all round; the board pads 12 14, so the inner box adds the 2.
const STRIP_CARD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
  padding: "0 var(--ss-space-2)",
  color: "var(--ss-color-ink)",
};
const STRIP_TOP: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
};
const STRIP_NAME: CSSProperties = {
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const STRIP_CHIP: CSSProperties = {
  fontSize: "var(--ss-type-micro-size)",
  fontWeight: "var(--ss-type-micro-weight)",
  color: "var(--ss-color-muted)",
};
const STRIP_FIGURE: CSSProperties = {
  fontSize: "var(--ss-type-stat-sm-size)",
  lineHeight: "var(--ss-type-stat-sm-line-height)",
  fontWeight: "var(--ss-type-stat-sm-weight)",
};
const STRIP_UNIT: CSSProperties = {
  fontSize: "var(--ss-type-admin-chip-size)",
  fontWeight: "var(--ss-type-admin-chip-weight)",
  color: "var(--ss-color-muted)",
};
const ARROW: CSSProperties = {
  flex: "none",
  alignSelf: "center",
  display: "flex",
  color: "var(--ss-color-input-border)",
};
const WRAP_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const STACK: CSSProperties = { display: "flex", flexDirection: "column" };
const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };
const STRONG: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};
const DANGER: CSSProperties = { color: "var(--ss-color-danger)" };
const MODAL_TEXT: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-admin-body-size)",
  color: "var(--ss-color-muted)",
};

const CHIP_DOT: Record<AgentChip, DotTone> = {
  running: "success",
  done: "muted",
  needs_person: "danger",
};

/** A flex item that holds one card or tile and lets it fill the item (the library sets no width of its own). */
function Slot({
  basis,
  grow = 1,
  children,
}: {
  basis: number;
  grow?: number;
  children: ReactNode;
}) {
  return (
    <div style={{ ...STACK, flex: `${grow} 1 ${basis}px`, minWidth: 0 }}>
      {children}
    </div>
  );
}

/** Like Slot, but a grid, so the one tile inside is as tall as the row: tiles of one row stay level. */
function TileSlot({ children }: { children: ReactNode }) {
  return (
    <div
      style={{
        display: "grid",
        gridTemplateColumns: "minmax(0, 1fr)",
        flex: "1 1 200px",
        minWidth: 0,
      }}
    >
      {children}
    </div>
  );
}

function StripCard({
  card,
  name,
  chip,
  onOpenAgent,
}: {
  card: StripCardVm;
  name: string;
  chip: AgentChip;
  onOpenAgent?: (slug: string) => void;
}) {
  const figure = "cents" in card ? rands(card.cents) : card.count;
  return (
    <div style={STRIP_CELL}>
      <CardLink
        surface="admin"
        href={`#agent/${card.slug}`}
        onClick={(event) => {
          if (!onOpenAgent || !isPlainLeftClick(event)) return;
          event.preventDefault();
          onOpenAgent(card.slug);
        }}
      >
        <div style={STRIP_CARD}>
          <div style={STRIP_TOP}>
            <AgentPortrait agent={card.slug} size={36} decorative />
            <Dot tone={CHIP_DOT[chip]} />
          </div>
          <span style={STRIP_NAME}>{name}</span>
          <span style={STRIP_CHIP}>{t(`p6.agentsOverview.chip.${chip}`)}</span>
          <span style={STRIP_FIGURE}>
            {figure}{" "}
            <span style={STRIP_UNIT}>
              {t(`p6.agentsOverview.strip.${card.slug}`)}
            </span>
          </span>
        </div>
      </CardLink>
    </div>
  );
}

function limitValue(row: LimitRow): string {
  return "cents" in row ? rands(row.cents) : String(row.count);
}

export type OverviewScreenProps = {
  vm: OverviewVm;
  /** A plain left click on an agent (its strip card or its name). */
  onOpenAgent?: (slug: string) => void;
  /** Pause all was confirmed in the dialog. Nothing is called until then. */
  onPauseAll?: () => void;
  /** A feed chip other than the open one was pressed. */
  onFeedTab?: (tab: FeedTab) => void;
  /** Previous or Next under the feed. */
  onFeedPage?: (direction: "previous" | "next") => void;
  /** The On switch of one agent was used. */
  onToggleAgent?: (slug: string, on: boolean) => void;
  /** The Today day picker was pressed. */
  onPickDay?: () => void;
};

/** The Agents overview page. */
export function OverviewScreen({
  vm,
  onOpenAgent,
  onPauseAll,
  onFeedTab,
  onFeedPage,
  onToggleAgent,
  onPickDay,
}: OverviewScreenProps) {
  const [asking, setAsking] = useState(false);
  const byslug = new Map(vm.agents.map((agent) => [agent.slug, agent]));
  const { tiles } = vm;
  const open =
    tiles.handedOver > 0 && tiles.stillOpen > 0
      ? tiles.stillOpen === 2 && tiles.handedOver === 2
        ? t("p6.agentsOverview.tiles.bothOpen")
        : t("p6.agentsOverview.tiles.stillOpen", { count: tiles.stillOpen })
      : undefined;
  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
      <div style={HEAD}>
        <PageTitle surface="admin">{t("p6.agentsOverview.title")}</PageTitle>
        <div style={ACTIONS}>
          <DropdownTrigger onClick={() => onPickDay?.()}>
            {t("p6.agentsOverview.today")}
          </DropdownTrigger>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => setAsking(true)}
          >
            {t("p6.agentsOverview.pauseAll")}
          </Button>
        </div>
      </div>
      <AgentsSubNav active="overview" />
      <div style={STRIP}>
        {vm.strip.map((card, index) => {
          const agent = byslug.get(card.slug);
          if (!agent) return null;
          return (
            <Fragment key={card.slug}>
              {index > 0 ? (
                <span style={ARROW}>
                  <Icon name="chevron-right" size={20} />
                </span>
              ) : null}
              <StripCard
                card={card}
                name={agent.name}
                chip={agent.chip}
                onOpenAgent={onOpenAgent}
              />
            </Fragment>
          );
        })}
      </div>
      <div style={WRAP_ROW}>
        <TileSlot>
          <StatTile
            label={t("p6.agentsOverview.tiles.jobsDone")}
            value={tiles.jobsDone}
          />
        </TileSlot>
        <TileSlot>
          <StatTile
            label={t("p6.agentsOverview.tiles.without")}
            value={`${tiles.withoutPersonPercent}%`}
          />
        </TileSlot>
        <TileSlot>
          <StatTile
            label={t("p6.agentsOverview.tiles.handedOver")}
            value={tiles.handedOver}
            caption={
              open === undefined ? undefined : (
                <span style={DANGER}>{open}</span>
              )
            }
          />
        </TileSlot>
        <TileSlot>
          <StatTile
            label={t("p6.agentsOverview.tiles.cost")}
            value={rands(tiles.costCents)}
            caption={t("p6.agentsOverview.tiles.perClient", {
              amount: rands(tiles.costPerClientCents),
            })}
          />
        </TileSlot>
      </div>
      <Card>
        <AgentTable
          agents={vm.agents}
          onOpenAgent={onOpenAgent}
          onToggleAgent={onToggleAgent}
        />
      </Card>
      <div style={{ ...WRAP_ROW, alignItems: "flex-start" }}>
        <Slot basis={520} grow={3}>
          <TodayFeed
            feed={vm.feed}
            onFeedTab={onFeedTab}
            onFeedPage={onFeedPage}
          />
        </Slot>
        <Slot basis={300}>
          <Card
            title={t("p6.agentsOverview.limits.title")}
            action={
              <TextLink href="#agents/rules">
                {t("p6.agentsOverview.limits.change")}
              </TextLink>
            }
          >
            <div style={STACK}>
              {vm.limits.map((row, index) => (
                <HairlineRow
                  key={row.key}
                  surface="admin"
                  ruled={index < vm.limits.length - 1}
                >
                  <span style={MUTED}>
                    {t(`p6.agentsOverview.limits.${row.key}`)}
                  </span>
                  <span style={STRONG}>{limitValue(row)}</span>
                </HairlineRow>
              ))}
            </div>
          </Card>
        </Slot>
      </div>
      <Modal
        open={asking}
        onClose={() => setAsking(false)}
        title={t("p6.agentsOverview.pause.title")}
        footer={
          <>
            <Button
              size="admin-34"
              variant="quiet"
              onClick={() => setAsking(false)}
            >
              {t("p6.agentsOverview.pause.cancel")}
            </Button>
            <Button
              size="admin-34"
              variant="primary"
              onClick={() => {
                setAsking(false);
                onPauseAll?.();
              }}
            >
              {t("p6.agentsOverview.pauseAll")}
            </Button>
          </>
        }
      >
        <p style={MODAL_TEXT}>{t("p6.agentsOverview.pause.text")}</p>
      </Modal>
    </AdminShell>
  );
}
