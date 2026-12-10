import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Button,
  Card,
  HairlineRow,
  IconTile,
  ProgressBar,
  Table,
  TextLink,
  VisuallyHidden,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import { formatRand } from "../shared/money.ts";
import {
  type HomeAgentLine,
  type HomeAgentSlug,
  type HomeAgentState,
  HOME_AGENTS,
  type HomeComingUp,
  type HomeEntrepreneurs,
  type HomeFunnel,
  type HomeNeedRow,
  type HomeNewestClient,
  type HomeSending,
  type HomeSendingNumber,
  barPercent,
  percentOf,
} from "./Home.vm.ts";
import { type HomeTarget, homePath } from "../shared/homeTargets.ts";

// The parts of the Home screen (admin/Main) that are a card each. Library parts and tokens only (scripts/ss-screen-rules.mjs);
// the rows and wraps are layout. Every link is a real link: `onGo` is called for a plain left click and the screen's parent
// decides where it goes.

export type { HomeTarget };

export type HomeGo = (
  target: HomeTarget,
  event: MouseEvent<HTMLElement>,
  id?: string,
) => void;

/** What the parent decides about the links on Home: where a plain click goes, and which targets are not open on this build. */
export type HomeLinks = {
  go?: HomeGo;
  /** Targets that look switched off and cannot be followed (a section that is not built, on a release build). */
  unavailable?: ReadonlySet<HomeTarget>;
};

/**
 * A link's address and its click. The address is the router's own (`#/needs`), so a Cmd-click or "open in a new window" lands
 * on a real route. A plain left click goes to the parent; anything else is left to the browser. An unavailable target has no
 * address and no click.
 */
export function linkFor(
  target: HomeTarget,
  links: HomeLinks | undefined,
  id?: string,
) {
  const disabled = links?.unavailable?.has(target) === true;
  return {
    href: `#${homePath(target, id)}`,
    disabled,
    onClick: (event: MouseEvent<HTMLElement>) => {
      if (disabled || links?.go === undefined) return;
      if (
        event.button !== 0 ||
        event.metaKey ||
        event.ctrlKey ||
        event.shiftKey ||
        event.altKey
      )
        return;
      event.preventDefault();
      links.go(target, event, id);
    },
  };
}

const MUTED: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};
const NAME: CSSProperties = {
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  // The board draws 22 over the 15.
  lineHeight: "var(--ss-type-media-title-line-height)",
};
const DETAIL: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  lineHeight: "var(--ss-type-card-title-line-height)",
  color: "var(--ss-color-muted)",
};
const SMALL: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  lineHeight: "var(--ss-type-admin-caption-lh-line-height)",
  color: "var(--ss-color-muted)",
};
const STACK: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const EMPTY: CSSProperties = { ...MUTED, margin: 0 };
const SOFT_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const SOFT_SLOT: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  flex: "1 1 130px",
  minWidth: 0,
};

const SOFT_TILE: CSSProperties = {
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-2)",
  padding: "var(--ss-space-12) var(--ss-space-14)",
  borderRadius: "var(--ss-radius-12)",
  background: "var(--ss-color-fill)",
};
const SOFT_VALUE: CSSProperties = {
  fontSize: "var(--ss-type-stat-sm-size)",
  lineHeight: "var(--ss-type-stat-sm-line-height)",
  fontWeight: "var(--ss-type-stat-sm-weight)",
};
const SOFT_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-lh-size)",
  lineHeight: "var(--ss-type-admin-caption-lh-line-height)",
  color: "var(--ss-color-muted)",
};

/** A grey figure tile. Unlike the library's soft StatTile the figure comes first in the text, as this board draws it. */
function SoftTile({
  label,
  value,
  success = false,
}: {
  label: string;
  value: ReactNode;
  success?: boolean;
}) {
  return (
    <div style={SOFT_TILE}>
      <span
        style={
          success
            ? { ...SOFT_VALUE, color: "var(--ss-color-success)" }
            : SOFT_VALUE
        }
      >
        {value}
      </span>
      <span style={SOFT_LABEL}>{label}</span>
    </div>
  );
}

/** The card's right-hand words ("Last 7 days"). */
export function CardNote({ children }: { children: ReactNode }) {
  return <span style={MUTED}>{children}</span>;
}

/** Soft tiles in a wrapping row, each filling its slot to the height of the row. */
function SoftTiles({ children }: { children: ReactNode[] }) {
  return (
    <div style={SOFT_ROW}>
      {children.map((tile, index) => (
        // The tiles never reorder under one view model, so the position is the identity.
        // biome-ignore lint/suspicious/noArrayIndexKey: fixed positions
        <div key={index} style={SOFT_SLOT}>
          {tile}
        </div>
      ))}
    </div>
  );
}

// ---- needs a person ----------------------------------------------------------------------------------------------

const NEED_KIND: CSSProperties = { flex: "0 0 9.375rem" };
const NEED_OWNER: CSSProperties = {
  flex: "0 0 7.5rem",
  fontSize: "var(--ss-type-admin-meta-size)",
  fontWeight: "var(--ss-type-admin-meta-strong-weight)",
};
const NEED_AGE: CSSProperties = {
  ...MUTED,
  flex: "0 0 3.75rem",
  textAlign: "right",
};

export function NeedsCard({
  rows,
  go,
}: {
  rows: HomeNeedRow[];
  go?: HomeLinks;
}) {
  const see = linkFor("needs", go);
  return (
    <Card
      title={t("home.needs.title")}
      action={
        <TextLink href={see.href} disabled={see.disabled} onClick={see.onClick}>
          {t("home.needs.seeAll")}
        </TextLink>
      }
    >
      {rows.length === 0 ? (
        <p style={EMPTY}>{t("home.needs.empty")}</p>
      ) : (
        <div style={LIST}>
          {rows.map((row, index) => {
            const last = index === rows.length - 1;
            const open = linkFor("need", go, row.id);
            return (
              <HairlineRow
                key={row.id}
                surface="admin"
                gap={14}
                padding={last ? 12 : 10}
                ruled={!last}
              >
                <div style={NEED_KIND}>
                  <Badge tone={row.tone} inline>
                    {row.kindLabel}
                  </Badge>
                </div>
                <div style={STACK}>
                  <span style={NAME}>{row.name}</span>
                  <span style={DETAIL}>{row.summary}</span>
                </div>
                <span style={NEED_OWNER}>{row.owner.name}</span>
                <span style={NEED_AGE}>{row.age}</span>
                <Button
                  size="admin-34"
                  variant="secondary"
                  href={open.href}
                  disabled={open.disabled}
                  onClick={open.onClick}
                >
                  {t("home.needs.open")}
                  <VisuallyHidden>{row.name}</VisuallyHidden>
                </Button>
              </HairlineRow>
            );
          })}
        </div>
      )}
    </Card>
  );
}

// ---- from found to paying ----------------------------------------------------------------------------------------

const FUNNEL: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-20)",
};
const STEP: CSSProperties = {
  flex: "1 1 9.375rem",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const STEP_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-strong-size)",
  fontWeight: "var(--ss-type-admin-meta-strong-weight)",
  color: "var(--ss-color-muted)",
};
const STEP_VALUE: CSSProperties = {
  fontSize: "var(--ss-type-stat-size)",
  lineHeight: "var(--ss-type-stat-line-height)",
  fontWeight: "var(--ss-type-stat-weight)",
};

function Step({
  label,
  value,
  whole,
  note,
}: {
  label: string;
  value: number;
  whole: number;
  note: string;
}) {
  return (
    <div style={STEP}>
      <span style={STEP_LABEL}>{label}</span>
      <span style={STEP_VALUE}>{value}</span>
      <ProgressBar
        value={barPercent(value, whole)}
        label={`${label}: ${value}`}
      />
      <span style={SMALL}>{note}</span>
    </div>
  );
}

/** "12% of offers", or "None yet" when there is nothing to take a share of. */
function shareNote(key: string, part: number, whole: number): string {
  const percent = percentOf(part, whole);
  return percent === null ? t("home.funnel.none") : t(key, { percent });
}

export function FunnelCard({ funnel }: { funnel: HomeFunnel }) {
  const offersPercent = percentOf(funnel.offersSent, funnel.found);
  const sentence = [
    t("home.funnel.paidLine", { paid: funnel.paid, offers: funnel.offersSent }),
    funnel.handedToEntrepreneurs === 1
      ? t("home.funnel.handedLineOne", { hours: funnel.ignoredHours })
      : t("home.funnel.handedLine", {
          count: funnel.handedToEntrepreneurs,
          hours: funnel.ignoredHours,
        }),
  ].join(" ");
  return (
    <Card
      title={t("home.funnel.title")}
      action={<CardNote>{t("home.funnel.range")}</CardNote>}
    >
      <div style={FUNNEL}>
        <Step
          label={t("home.funnel.found")}
          value={funnel.found}
          whole={funnel.found}
          note={t("home.funnel.foundNote")}
        />
        <Step
          label={t("home.funnel.offers")}
          value={funnel.offersSent}
          whole={funnel.found}
          note={
            offersPercent === 50
              ? t("home.funnel.offersHalf")
              : shareNote(
                  "home.funnel.offersNote",
                  funnel.offersSent,
                  funnel.found,
                )
          }
        />
        <Step
          label={t("home.funnel.saidBuildIt")}
          value={funnel.saidBuildIt}
          whole={funnel.found}
          note={shareNote(
            "home.funnel.saidBuildItNote",
            funnel.saidBuildIt,
            funnel.offersSent,
          )}
        />
        <Step
          label={t("home.funnel.ready")}
          value={funnel.previewReady}
          whole={funnel.found}
          note={t("home.funnel.readyNote", { count: funnel.previewsBuilding })}
        />
        <Step
          label={t("home.funnel.opened")}
          value={funnel.opened}
          whole={funnel.found}
          note={shareNote(
            "home.funnel.openedNote",
            funnel.opened,
            funnel.previewReady,
          )}
        />
        <Step
          label={t("home.funnel.paid")}
          value={funnel.paid}
          whole={funnel.found}
          note={shareNote("home.funnel.paidNote", funnel.paid, funnel.opened)}
        />
      </div>
      <span style={DETAIL}>{sentence}</span>
    </Card>
  );
}

// ---- WhatsApp sending --------------------------------------------------------------------------------------------

const NUMBER_NAME: CSSProperties = { ...STACK, flex: "1 1 12.5rem" };
const NUMBER_BAR: CSSProperties = {
  flex: "2 1 13.75rem",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const NUMBER_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

function numberBadge(number: HomeSendingNumber): {
  tone: BadgeTone;
  text: string;
} {
  if (number.state === "cap_reached")
    return { tone: "info", text: t("home.sending.capReached") };
  if (number.state === "starts_at")
    return {
      tone: "neutral",
      text: t("home.sending.startsAt", { time: number.startsAt ?? "" }),
    };
  return { tone: "success", text: t("home.sending.sendingNow") };
}

export function SendingCard({ sending }: { sending: HomeSending }) {
  const healthy = sending.state === "healthy";
  return (
    <Card
      title={t("home.sending.title")}
      action={
        <Badge tone={healthy ? "success" : "danger"}>
          {healthy
            ? t("home.sending.healthy")
            : t("home.sending.needsAttention")}
        </Badge>
      }
    >
      <SoftTiles>
        {[
          <SoftTile
            key="sent"
            label={t("home.sending.sentLabel")}
            value={t("home.sending.sentOf", {
              sent: sending.sentToday,
              cap: sending.cap,
            })}
          />,
          <SoftTile
            key="quality"
            label={t("home.sending.qualityLabel")}
            value={t(`home.sending.quality.${sending.quality}`)}
            success={sending.quality === "green"}
          />,
          <SoftTile
            key="replies"
            label={t("home.sending.replies")}
            value={sending.repliesToday}
          />,
          <SoftTile
            key="blocked"
            label={t("home.sending.blocked")}
            value={sending.blocked7d}
          />,
          <SoftTile
            key="optedOut"
            label={t("home.sending.optedOut")}
            value={sending.optedOut7d}
          />,
        ]}
      </SoftTiles>
      <div style={LIST}>
        {sending.numbers.map((number, index) => {
          const last = index === sending.numbers.length - 1;
          const badge = numberBadge(number);
          return (
            <HairlineRow
              key={number.name}
              surface="admin"
              gap={14}
              wrap
              padding={last ? 12 : 10}
              ruled={!last}
            >
              <div style={NUMBER_NAME}>
                <span style={NAME}>{number.name}</span>
                <span style={SMALL}>{number.owner}</span>
              </div>
              <div style={NUMBER_BAR}>
                <span style={NUMBER_TEXT}>
                  {t("home.sending.numberProgress", {
                    sent: number.sentToday,
                    cap: number.cap,
                  })}
                </span>
                <ProgressBar
                  value={barPercent(number.sentToday, number.cap)}
                  label={t("home.sending.numberProgress", {
                    sent: number.sentToday,
                    cap: number.cap,
                  })}
                />
              </div>
              <Badge tone={badge.tone}>{badge.text}</Badge>
            </HairlineRow>
          );
        })}
      </div>
    </Card>
  );
}

// ---- what the agents did today -----------------------------------------------------------------------------------

const AGENT_ICON = {
  scout: "search",
  messenger: "send",
  designer: "eye",
  publisher: "grid",
  success: "users",
  bookkeeper: "card",
} as const;
const AGENT_TONE: Record<HomeAgentState, BadgeTone> = {
  running: "success",
  done_for_today: "neutral",
  needs_a_person: "danger",
};
const AGENT_TEXT: CSSProperties = { ...STACK, flex: "3 1 16.25rem" };
const AGENT_FIGURE: CSSProperties = {
  flex: "0 0 6.875rem",
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-end",
};
const AGENT_VALUE: CSSProperties = {
  fontSize: "var(--ss-type-stat-sm-size)",
  fontWeight: "var(--ss-type-stat-sm-weight)",
  lineHeight: "var(--ss-type-title-md-line-height)",
};
const AGENT_STATE: CSSProperties = {
  flex: "0 0 6rem",
  display: "flex",
  justifyContent: "flex-end",
};
// The board draws the last row 14 above and below; the row takes 12, the wrapper the other 2.
const LAST_ROW_EXTRA: CSSProperties = { padding: "var(--ss-space-2) 0" };

export function AgentsCard({
  lines,
  go,
}: {
  lines: Record<HomeAgentSlug, HomeAgentLine | null>;
  go?: HomeLinks;
}) {
  const drawn = HOME_AGENTS.flatMap((slug) => {
    const line = lines[slug];
    return line === null ? [] : [{ slug, line }];
  });
  const see = linkFor("agents", go);
  return (
    <Card
      title={t("home.agents.title")}
      action={
        <TextLink href={see.href} disabled={see.disabled} onClick={see.onClick}>
          {t("home.agents.seeAll")}
        </TextLink>
      }
    >
      {drawn.length === 0 ? (
        <p style={EMPTY}>{t("home.agents.empty")}</p>
      ) : (
        <div style={LIST}>
          {drawn.map(({ slug, line }, index) => {
            const last = index === drawn.length - 1;
            const row = (
              <HairlineRow
                key={slug}
                surface="admin"
                gap={14}
                wrap
                padding={last ? 12 : 10}
                ruled={!last}
              >
                <IconTile
                  size={44}
                  shape="square"
                  tone="neutral"
                  icon={AGENT_ICON[slug]}
                />
                <div style={AGENT_TEXT}>
                  <span style={NAME}>{t(`home.agents.names.${slug}`)}</span>
                  <span style={DETAIL}>{line.line}</span>
                </div>
                <div style={AGENT_FIGURE}>
                  <span style={AGENT_VALUE}>
                    {line.cents ? formatRand(line.value) : line.value}
                  </span>
                  <span style={NUMBER_TEXT}>{line.unit}</span>
                </div>
                <div style={AGENT_STATE}>
                  <Badge tone={AGENT_TONE[line.state]}>
                    {t(`home.agents.states.${line.state}`)}
                  </Badge>
                </div>
              </HairlineRow>
            );
            return last ? (
              <div key={slug} style={LAST_ROW_EXTRA}>
                {row}
              </div>
            ) : (
              row
            );
          })}
        </div>
      )}
    </Card>
  );
}

// ---- entrepreneurs -----------------------------------------------------------------------------------------------

const BLOCK: CSSProperties = { display: "block" };
const AREA: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

export function EntrepreneursCard({
  data,
  go,
}: {
  data: HomeEntrepreneurs;
  go?: HomeLinks;
}) {
  const see = linkFor("entrepreneurs", go);
  const showOwed = data.owedCents !== null;
  const columns = [
    { key: "name", header: t("home.entrepreneurs.colName") },
    {
      key: "calls",
      header: t("home.entrepreneurs.colCalls"),
      align: "right" as const,
    },
    {
      key: "closed",
      header: t("home.entrepreneurs.colClosed"),
      align: "right" as const,
    },
    {
      key: "clients",
      header: t("home.entrepreneurs.colClients"),
      align: "right" as const,
    },
    ...(showOwed
      ? [
          {
            key: "owed",
            header: t("home.entrepreneurs.colOwed"),
            align: "right" as const,
          },
        ]
      : []),
  ];
  return (
    <Card
      title={t("home.entrepreneurs.title")}
      action={
        <TextLink href={see.href} disabled={see.disabled} onClick={see.onClick}>
          {t("home.entrepreneurs.seeAll")}
        </TextLink>
      }
    >
      <SoftTiles>
        {[
          <SoftTile
            key="active"
            label={t("home.entrepreneurs.active")}
            value={data.active}
          />,
          <SoftTile
            key="calls"
            label={t("home.entrepreneurs.calls")}
            value={data.callsWaiting}
          />,
          <SoftTile
            key="closed"
            label={t("home.entrepreneurs.closed")}
            value={data.closedThisMonth}
          />,
          ...(data.owedCents === null
            ? []
            : [
                <SoftTile
                  key="owed"
                  label={t("home.entrepreneurs.owed")}
                  value={formatRand(data.owedCents)}
                />,
              ]),
        ]}
      </SoftTiles>
      {data.rows.length === 0 ? (
        <p style={EMPTY}>{t("home.entrepreneurs.empty")}</p>
      ) : (
        <Table
          label={t("home.entrepreneurs.tableLabel")}
          columns={columns}
          rows={data.rows.map((row) => ({
            id: row.id,
            cells: {
              name: (
                <>
                  <b style={BLOCK}>{row.name}</b>
                  <span style={AREA}>{row.area}</span>
                </>
              ),
              calls: row.callsWaiting,
              closed: row.closedThisMonth,
              clients: row.clients,
              owed: row.owedCents === null ? "" : formatRand(row.owedCents),
            },
          }))}
        />
      )}
    </Card>
  );
}

// ---- coming up, newest clients -----------------------------------------------------------------------------------

const WHEN: CSSProperties = {
  flex: "0 0 4rem",
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-accent-ink)",
};

function DatedList({
  rows,
}: {
  rows: ReadonlyArray<{
    id: string;
    when: string;
    title: string;
    detail: string;
  }>;
}) {
  return (
    <div style={LIST}>
      {rows.map((row, index) => (
        <HairlineRow
          key={row.id}
          surface="admin"
          align="start"
          padding={10}
          ruled={index < rows.length - 1}
        >
          <span style={WHEN}>{row.when}</span>
          <span style={STACK}>
            <span style={NAME}>{row.title}</span>
            <span style={SMALL}>{row.detail}</span>
          </span>
        </HairlineRow>
      ))}
    </div>
  );
}

export function ComingUpCard({ rows }: { rows: HomeComingUp[] }) {
  return (
    <Card title={t("home.comingUp.title")}>
      {rows.length === 0 ? (
        <p style={EMPTY}>{t("home.comingUp.empty")}</p>
      ) : (
        <DatedList rows={rows} />
      )}
    </Card>
  );
}

export function NewestClientsCard({
  rows,
  go,
}: {
  rows: HomeNewestClient[];
  go?: HomeLinks;
}) {
  const see = linkFor("clients", go);
  return (
    <Card
      title={t("home.newest.title")}
      action={
        <TextLink href={see.href} disabled={see.disabled} onClick={see.onClick}>
          {t("home.newest.seeAll")}
        </TextLink>
      }
    >
      {rows.length === 0 ? (
        <p style={EMPTY}>{t("home.newest.empty")}</p>
      ) : (
        <DatedList
          rows={rows.map((row) => ({
            id: row.id,
            when: row.when,
            title: row.name,
            detail: row.detail,
          }))}
        />
      )}
    </Card>
  );
}
