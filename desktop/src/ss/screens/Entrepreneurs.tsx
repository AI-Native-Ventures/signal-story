import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Button,
  Card,
  DropdownTrigger,
  FilterChip,
  isPlainLeftClick,
  Notice,
  ProgressBar,
  Spinner,
  StatTile,
  Table,
  type TableColumn,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { useSyncedState } from "../shared/useSyncedState.ts";
import { day, monthName, monthYear, rand } from "./entrepreneursFormat.ts";
import {
  EntrepreneursLayout,
  type EntrepreneursTab,
} from "./EntrepreneursLayout.tsx";
import { PairRows, PersonCell } from "./EntrepreneursParts.tsx";
import {
  closeTrend,
  type EntrepreneursVm,
  filterCounts,
  PEOPLE_FILTERS,
  type PeopleFilter,
  type PersonRow,
  type PersonStatus,
  visiblePeople,
} from "./Entrepreneurs.vm.ts";

// admin/Entrepreneurs: the People page. Figures, the people with a chip for each state and a sort, the call queue and the
// payout card. The chip on screen starts from the model and follows it; choosing a chip shows that group at once and reports
// it. The money (two tiles, two columns, the owed tile and the payout card) is drawn only when the model has `money`: for
// someone who runs the day the model has none, so none can be drawn. Sharing out is one action at a time, whichever of the
// two buttons starts it.

export type EntrepreneursScreenProps = {
  vm: EntrepreneursVm;
  /** A tab other than People was pressed. */
  onTab?: (tab: EntrepreneursTab, event: MouseEvent<HTMLElement>) => void;
  /** A chip was chosen. */
  onFilter?: (filter: PeopleFilter) => void;
  /** The sort dropdown was pressed. Its menu belongs to the screen that wires this one. */
  onOpenSort?: () => void;
  /** The month dropdown was pressed. Its menu belongs to the screen that wires this one. */
  onOpenMonth?: () => void;
  /** A person's name was pressed. */
  onOpenPerson?: (id: string) => void;
  /** Share out calls (the header button or the queue row) was pressed. Sent once until it settles. */
  onShareOut?: () => Promise<void> | void;
  /** Open queue, or one of the three queue tiles (with the reason it stands for). */
  onOpenQueue?: (reason?: QueueReason) => void;
  /** Invite was pressed. A plain click goes here; a modified click opens the link in a new tab. */
  onInvite?: () => void;
  onPastPayouts?: () => void;
  onReviewAndPay?: () => void;
};

/** The three reasons a call is in the queue. */
export type QueueReason = "offerIgnored" | "previewUnopened" | "askedForPerson";

const WRAP: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const TILE_SLOT: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  flex: "1 1 200px",
  minWidth: 0,
};
const CHIP_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-10)",
};
const CHIPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const BOTTOM: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const QUEUE_CELL: CSSProperties = {
  flex: "3 1 460px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const PAYOUT_CELL: CSSProperties = {
  flex: "2 1 320px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const REASONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const REASON_SLOT: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  flex: "1 1 130px",
  minWidth: 0,
};
const BIG: CSSProperties = {
  fontSize: "var(--ss-type-stat-size)",
  fontWeight: "var(--ss-type-stat-weight)",
};
const BUTTONS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const BAR: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};
const STRONG: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const GOOD: CSSProperties = {
  color: "var(--ss-color-success)",
  fontSize: "var(--ss-type-stat-caption-size)",
  fontWeight: "var(--ss-type-stat-caption-weight)",
};
const BAD: CSSProperties = {
  color: "var(--ss-color-danger)",
  fontSize: "var(--ss-type-stat-caption-size)",
  fontWeight: "var(--ss-type-stat-caption-weight)",
};
// The badge that acts (Share out) is a button with no look of its own: the badge is the look.
const BADGE_BUTTON: CSSProperties = {
  background: "none",
  border: 0,
  padding: 0,
  margin: 0,
  font: "inherit",
  color: "inherit",
  cursor: "pointer",
};

const STATUS_TONE: Record<PersonStatus, BadgeTone> = {
  active: "success",
  joining: "attention",
  paused: "neutral",
};

function Slot({ children }: { children: ReactNode }) {
  return <div style={TILE_SLOT}>{children}</div>;
}

function columns(withMoney: boolean): TableColumn[] {
  return [
    {
      key: "person",
      header: t("p5.entrepreneurs.people.table.person"),
      rowHeader: true,
    },
    {
      key: "status",
      header: t("p5.entrepreneurs.people.table.status"),
      hideHeader: true,
    },
    { key: "waiting", header: t("p5.entrepreneurs.people.table.waiting") },
    {
      key: "week",
      header: t("p5.entrepreneurs.people.table.week"),
      align: "right",
    },
    {
      key: "closed",
      header: t("p5.entrepreneurs.people.table.closed"),
      align: "right",
    },
    {
      key: "closes",
      header: t("p5.entrepreneurs.people.table.closes"),
      align: "right",
    },
    {
      key: "clients",
      header: t("p5.entrepreneurs.people.table.clients"),
      align: "right",
    },
    {
      key: "supports",
      header: t("p5.entrepreneurs.people.table.supports"),
      align: "right",
    },
    ...(withMoney
      ? ([
          {
            key: "bringsIn",
            header: t("p5.entrepreneurs.people.table.bringsIn"),
            align: "right",
          },
          {
            key: "earns",
            header: t("p5.entrepreneurs.people.table.earns"),
            align: "right",
          },
        ] satisfies TableColumn[])
      : []),
    { key: "last", header: t("p5.entrepreneurs.people.table.last") },
  ];
}

/** The People page of Entrepreneurs. */
export function EntrepreneursScreen({
  vm,
  onTab,
  onFilter,
  onOpenSort,
  onOpenMonth,
  onOpenPerson,
  onShareOut,
  onOpenQueue,
  onInvite,
  onPastPayouts,
  onReviewAndPay,
}: EntrepreneursScreenProps) {
  const [filter, setFilter] = useSyncedState(vm.filter);
  const share = useGuardedAction(onShareOut, "Share out calls");
  const { tiles, queue, money } = vm;
  const counts = filterCounts(vm.people);
  const rows = visiblePeople(vm.people, filter, vm.sort);
  const trend = closeTrend(tiles.closesOneIn, tiles.previousClosesOneIn);
  const monthLabel = monthName(vm.month);

  const rowOf = (p: PersonRow) => ({
    id: p.id,
    cells: {
      person: (
        <PersonCell
          name={p.name}
          area={p.area}
          href={`#entrepreneurs/${p.id}`}
          onOpen={() => onOpenPerson?.(p.id)}
        />
      ),
      status: (
        <Badge tone={STATUS_TONE[p.status]} inline>
          {p.statusText}
        </Badge>
      ),
      waiting:
        p.waiting === null ? null : (
          <div style={BAR}>
            <ProgressBar
              value={p.waiting}
              max={p.waitingMax}
              width={64}
              tone={p.waitingBusy ? "accent" : "ink"}
              label={t("p5.entrepreneurs.people.waitingBar", {
                waiting: p.waiting,
                max: p.waitingMax,
                name: p.name,
              })}
            />
            <span style={STRONG}>{p.waiting}</span>
          </div>
        ),
      week: p.callsThisWeek,
      closed: p.closedThisMonth,
      closes:
        p.closesOneIn === null
          ? null
          : t("p5.entrepreneurs.oneIn", { n: p.closesOneIn }),
      clients: p.clients,
      supports: p.supports,
      bringsIn: p.money ? rand(p.money.bringsInCents) : null,
      earns: p.money ? <b>{rand(p.money.earnsCents)}</b> : null,
      last: p.lastActive,
    },
  });

  const shareBadge = (
    <button
      type="button"
      style={BADGE_BUTTON}
      aria-busy={share.pending ? "true" : undefined}
      onClick={() => share.run()}
    >
      <Badge tone="attention" inline={!share.pending}>
        {share.pending ? <Spinner /> : null}
        {t("p5.entrepreneurs.queue.shareOut")}
      </Badge>
    </button>
  );

  const reason = (key: QueueReason, label: string, value: number) => (
    // The tile is one link; the click is read here so a plain click reports the reason, a modified click opens a new tab.
    // biome-ignore lint/a11y/noStaticElementInteractions: the link inside takes the keys and the focus
    // biome-ignore lint/a11y/useKeyWithClickEvents: Enter on the link inside arrives here as a click
    <div
      key={key}
      style={REASON_SLOT}
      onClick={(event) => {
        if (!onOpenQueue || !isPlainLeftClick(event)) return;
        event.preventDefault();
        onOpenQueue(key);
      }}
    >
      <StatTile
        tone="outlined"
        label={label}
        value={value}
        href={`#entrepreneurs/queue/${key}`}
      />
    </div>
  );

  const actions = (
    <>
      <DropdownTrigger
        label={t("p5.entrepreneurs.people.monthLabel")}
        onClick={() => onOpenMonth?.()}
      >
        {monthYear(vm.month)}
      </DropdownTrigger>
      <Button
        size="admin-34"
        variant="secondary"
        loading={share.pending}
        onClick={() => share.run()}
      >
        {t("p5.entrepreneurs.people.shareOutCalls")}
      </Button>
      <Button
        size="admin-40"
        href="#entrepreneurs/invite"
        onClick={(event) => {
          if (!onInvite || !isPlainLeftClick(event)) return;
          event.preventDefault();
          onInvite();
        }}
      >
        {t("p5.entrepreneurs.people.invite")}
      </Button>
    </>
  );

  return (
    <EntrepreneursLayout
      active="people"
      needsCount={vm.needsCount}
      actions={actions}
      onTab={onTab}
    >
      {share.failed ? (
        <Notice surface="admin" tone="danger">
          {t("p5.entrepreneurs.people.shareOutFailed")}
        </Notice>
      ) : null}
      <div style={WRAP}>
        <Slot>
          <StatTile
            label={t("p5.entrepreneurs.tiles.active")}
            value={tiles.active}
            caption={t("p5.entrepreneurs.tiles.joiningMore", {
              count: tiles.joining,
            })}
          />
        </Slot>
        {money ? (
          <>
            <Slot>
              <StatTile
                label={t("p5.entrepreneurs.tiles.closed")}
                value={money.closed.count}
                caption={t("p5.entrepreneurs.tiles.closedShare", {
                  percent: money.closed.percentOfClients,
                })}
              />
            </Slot>
            <Slot>
              <StatTile
                label={t("p5.entrepreneurs.tiles.bringIn")}
                value={rand(money.bringsInCents)}
                caption={t("p5.entrepreneurs.tiles.aMonth")}
              />
            </Slot>
          </>
        ) : null}
        <Slot>
          <StatTile
            label={t("p5.entrepreneurs.tiles.callsWaiting")}
            value={tiles.callsWaiting}
            caption={t("p5.entrepreneurs.tiles.oldest", {
              age: tiles.oldestWaiting,
            })}
          />
        </Slot>
        <Slot>
          <StatTile
            label={t("p5.entrepreneurs.tiles.closes")}
            value={t("p5.entrepreneurs.oneIn", { n: tiles.closesOneIn })}
            caption={
              trend === null ? undefined : (
                <span style={trend.direction === "up" ? GOOD : BAD}>
                  {t(
                    trend.direction === "up"
                      ? "p5.entrepreneurs.tiles.closesUp"
                      : "p5.entrepreneurs.tiles.closesDown",
                    { n: trend.previous },
                  )}
                </span>
              )
            }
          />
        </Slot>
        {money ? (
          <Slot>
            <StatTile
              label={t("p5.entrepreneurs.tiles.owed", { month: monthLabel })}
              value={rand(money.payout.owedCents)}
              caption={t("p5.entrepreneurs.tiles.paidOn", {
                day: day(money.payout.payDate),
              })}
            />
          </Slot>
        ) : null}
      </div>
      <Card>
        <div style={CHIP_ROW}>
          {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw */}
          <div
            role="group"
            aria-label={t("p5.entrepreneurs.people.chips.label")}
            style={CHIPS}
          >
            {PEOPLE_FILTERS.map((id) => (
              <FilterChip
                key={id}
                label={t(`p5.entrepreneurs.people.chips.${id}`)}
                count={counts[id]}
                selected={filter === id}
                onChange={() => {
                  if (filter === id) return;
                  setFilter(id);
                  onFilter?.(id);
                }}
              />
            ))}
          </div>
          <DropdownTrigger onClick={() => onOpenSort?.()}>
            {t("p5.entrepreneurs.people.sort.label", {
              by: t(`p5.entrepreneurs.people.sort.by.${vm.sort}`),
            })}
          </DropdownTrigger>
        </div>
        <Table
          label={t("p5.entrepreneurs.people.table.label")}
          columns={columns(money !== null)}
          rows={rows.map(rowOf)}
        />
      </Card>
      <div style={BOTTOM}>
        <div style={QUEUE_CELL}>
          <Card
            title={t("p5.entrepreneurs.queue.title")}
            action={
              <Button
                size="admin-34"
                variant="secondary"
                href="#entrepreneurs/queue"
                onClick={(event) => {
                  if (!onOpenQueue || !isPlainLeftClick(event)) return;
                  event.preventDefault();
                  onOpenQueue();
                }}
              >
                {t("p5.entrepreneurs.queue.open")}
              </Button>
            }
          >
            <div style={REASONS}>
              {reason(
                "offerIgnored",
                t("p5.entrepreneurs.queue.offerIgnored"),
                queue.offerIgnored,
              )}
              {reason(
                "previewUnopened",
                t("p5.entrepreneurs.queue.previewUnopened"),
                queue.previewUnopened,
              )}
              {reason(
                "askedForPerson",
                t("p5.entrepreneurs.queue.askedForPerson"),
                queue.askedForPerson,
              )}
            </div>
            <PairRows
              rows={[
                {
                  id: "notGiven",
                  label: t("p5.entrepreneurs.queue.notGiven"),
                  value: (
                    <span>
                      {queue.notGivenYet} {shareBadge}
                    </span>
                  ),
                },
                {
                  id: "noAnswer",
                  label: t("p5.entrepreneurs.queue.calledNoAnswer"),
                  value: queue.calledNoAnswer,
                },
                {
                  id: "queries",
                  label: t("p5.entrepreneurs.queue.commissionQueries"),
                  value: (
                    <span>
                      {queue.commissionQueries}{" "}
                      <Badge tone="danger" inline>
                        {t("p5.entrepreneurs.queue.needsYou")}
                      </Badge>
                    </span>
                  ),
                },
              ]}
            />
          </Card>
        </div>
        {money ? (
          <div style={PAYOUT_CELL}>
            <Card
              title={t("p5.entrepreneurs.payout.title", { month: monthLabel })}
              action={
                <Badge tone="neutral" inline>
                  {t("p5.entrepreneurs.payout.due", {
                    day: day(money.payout.payDate, "short"),
                  })}
                </Badge>
              }
            >
              <span style={BIG}>{rand(money.payout.owedCents)}</span>
              <PairRows
                ruledLast
                rows={[
                  {
                    id: "commission",
                    label: t("p5.entrepreneurs.payout.commission"),
                    value: rand(money.payout.commissionCents),
                  },
                  {
                    id: "support",
                    label: t(
                      money.payout.supportClients === 1
                        ? "p5.entrepreneurs.payout.supportOne"
                        : "p5.entrepreneurs.payout.supportMany",
                      { count: money.payout.supportClients },
                    ),
                    value: rand(money.payout.supportCents),
                  },
                ]}
              />
              <PairRows
                rows={money.payout.lines.map((line) => ({
                  id: line.id,
                  label: line.name,
                  value: rand(line.cents),
                }))}
              />
              <div style={BUTTONS}>
                <Button
                  size="admin-34"
                  variant="secondary"
                  onClick={() => onPastPayouts?.()}
                >
                  {t("p5.entrepreneurs.payout.past")}
                </Button>
                <Button size="admin-40" onClick={() => onReviewAndPay?.()}>
                  {t("p5.entrepreneurs.payout.review")}
                </Button>
              </div>
            </Card>
          </div>
        ) : null}
      </div>
    </EntrepreneursLayout>
  );
}
