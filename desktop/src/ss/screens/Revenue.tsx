import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  type BadgeTone,
  Button,
  Card,
  Divider,
  DropdownTrigger,
  FactRows,
  FilterChip,
  MonthBars,
  ProgressBar,
  SearchField,
  Segmented,
  StatTile,
  Table,
  VisuallyHidden,
  navigateClick,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import { tCount } from "./countText.ts";
import { GuardedButton } from "./GuardedButton.tsx";
import { ListPager } from "./ListPager.tsx";
import {
  FAILED_STAGES,
  type FailedStage,
  PAYMENT_FILTERS,
  type PaymentFilter,
  type PaymentFor,
  type PaymentMethod,
  type PaymentRowVm,
  type PaymentStatus,
  REVENUE_GRAINS,
  REVENUE_RANGES,
  type RevenueGrain,
  type RevenueRange,
  type RevenueVm,
  chartMax,
  collectedThisCycle,
  sourcesTotal,
  waterfallNow,
} from "./Revenue.vm.ts";
import { RevenueHeader } from "./RevenueHeader.tsx";
import type { RevenueTab } from "./RevenueTabs.tsx";
import { StatTileRow } from "./StatTileRow.tsx";
import {
  formatRand,
  formatRandCompact,
  formatRandSigned,
  percentOf,
} from "./randFormat.ts";

// admin/Payments: Revenue, the Overview tab. Library parts and tokens only (scripts/ss-screen-rules.mjs). The chart is the
// library's MonthBars; the numbers under it are the waterfall from the start of the month to now.

const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
// A card in a row of cards: it takes the row's height (a grid item stretches).
const CELL: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  minWidth: 0,
};
const CHART_CELL: CSSProperties = { ...CELL, flex: "3 1 520px" };
const SOURCES_CELL: CSSProperties = { ...CELL, flex: "2 1 340px" };
const FAILED_CELL: CSSProperties = { ...CELL, flex: "3 1 480px" };
const OUT_CELL: CSSProperties = { ...CELL, flex: "2 1 320px" };
const CONTROLS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "space-between",
  gap: "var(--ss-space-8)",
};
const STEPS: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "repeat(5, minmax(0, 1fr))",
  gap: "var(--ss-space-8)",
};
const STEP: CSSProperties = {
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  gap: "var(--ss-space-2)",
  padding: "var(--ss-space-12)",
  borderRadius: "var(--ss-radius-12)",
  background: "var(--ss-color-fill)",
};
const STEP_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const STEP_VALUE: CSSProperties = {
  fontSize: "var(--ss-type-h2-admin-size)",
  fontWeight: "var(--ss-type-h2-admin-weight)",
};
const SOURCES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-12)",
};
const SOURCE: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const SOURCE_LINE: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  gap: "var(--ss-space-10)",
  fontSize: "var(--ss-type-admin-meta-size)",
};
const SOURCE_COUNT: CSSProperties = {
  color: "var(--ss-color-muted)",
  fontWeight: "var(--ss-type-helper-weight)",
};
const CARDS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const CARD_SLOT: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  flex: "1 1 160px",
  minWidth: 0,
};
const FILTERS: CSSProperties = {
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
const SEARCH: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const BLOCK: CSSProperties = { display: "block" };
const NOTE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const UP: CSSProperties = { color: "var(--ss-color-success)" };
const DOWN: CSSProperties = { color: "var(--ss-color-danger)" };

const STATUS_TONE: Record<PaymentStatus, BadgeTone> = {
  paid: "success",
  due: "attention",
  failed: "danger",
};
const METHOD_KEY: Record<PaymentMethod, string> = {
  card: "p4.revenue.payments.method.card",
  debit_order: "p4.revenue.payments.method.debitOrder",
};
const FILTER_KEY: Record<PaymentFilter, string> = {
  all: "p4.revenue.payments.filters.all",
  paid: "p4.revenue.payments.filters.paid",
  due: "p4.revenue.payments.filters.due",
  failed: "p4.revenue.payments.filters.failed",
};
const SOURCE_KEY = {
  entrepreneurs: "p4.revenue.sources.entrepreneurs",
  alone: "p4.revenue.sources.alone",
  friend: "p4.revenue.sources.friend",
  website: "p4.revenue.sources.website",
} as const;

/** "First payment, 18 of 30 days", "R500 plan, 1 add-on", "R1,500 plan". */
export function paymentForText(value: PaymentFor): string {
  if (value.kind === "first_payment") {
    return t("p4.revenue.payments.for.firstPayment", {
      days: value.days,
      of: value.of,
    });
  }
  const plan = t("p4.revenue.payments.for.plan", {
    price: formatRand(value.planCents),
  });
  if (value.addOns === 0) return plan;
  return t(
    value.addOns === 1
      ? "p4.revenue.payments.for.withAddOn"
      : "p4.revenue.payments.for.withAddOns",
    { plan, count: value.addOns },
  );
}

/** The caption under "Money each month": up, down or the same as the month before. */
function changeCaption(vm: RevenueVm): ReactNode {
  const { changeCents, comparedTo } = vm.monthlyMoney;
  if (changeCents > 0) {
    return (
      <span style={UP}>
        {t("p4.revenue.tiles.up", {
          amount: formatRand(changeCents),
          month: comparedTo,
        })}
      </span>
    );
  }
  if (changeCents < 0) {
    return (
      <span style={DOWN}>
        {t("p4.revenue.tiles.down", {
          amount: formatRand(-changeCents),
          month: comparedTo,
        })}
      </span>
    );
  }
  return t("p4.revenue.tiles.same", { month: comparedTo });
}

export type CycleCardId = "last_run" | "since" | "failed" | "next_run";

export type RevenueScreenProps = {
  vm: RevenueVm;
  /** The cycle button was pressed: the parent shows its picker and updates `vm.period`. */
  onChoosePeriod?: () => void;
  /** "Export". Async: the button shows its ring until it settles. */
  onExport?: () => Promise<void> | void;
  /** A Revenue tab was chosen (plain left click). */
  onTab?: (tab: RevenueTab, event: MouseEvent<HTMLElement>) => void;
  /** The chart's range or grain was picked; the parent loads the bars and updates `vm.chart`. */
  onRange?: (range: RevenueRange) => void;
  onGrain?: (grain: RevenueGrain) => void;
  /** "See all 3" on Failed payments, and "See payouts" on Going out. */
  onSeeFailed?: (event: MouseEvent<HTMLElement>) => void;
  onSeePayouts?: (event: MouseEvent<HTMLElement>) => void;
  /** A cycle card (last run, since, failed, next run) was opened (plain left click; Cmd-click goes to the browser). */
  onOpenCycle?: (id: CycleCardId, event: MouseEvent<HTMLElement>) => void;
  /** A failed-stage tile (retrying, being called, paused, taken down) was opened (plain left click). */
  onOpenFailedStage?: (
    stage: FailedStage,
    event: MouseEvent<HTMLElement>,
  ) => void;
  /** The payments filters. */
  onFilter?: (filter: PaymentFilter) => void;
  onSearch?: (text: string) => void;
  onChoosePlan?: () => void;
  onChooseMethod?: () => void;
  /** A payment's Invoice (a paid payment) or Open (any other). */
  onInvoice?: (id: string) => Promise<void> | void;
  onOpenPayment?: (id: string, event: MouseEvent<HTMLElement>) => void;
  /** The pager gives the cursor of the page asked for. */
  onPage?: (cursor: string) => void;
};

export function RevenueScreen({
  vm,
  onChoosePeriod,
  onExport,
  onTab,
  onRange,
  onGrain,
  onSeeFailed,
  onSeePayouts,
  onOpenCycle,
  onOpenFailedStage,
  onFilter,
  onSearch,
  onChoosePlan,
  onChooseMethod,
  onInvoice,
  onOpenPayment,
  onPage,
}: RevenueScreenProps) {
  const collected = collectedThisCycle(vm);
  const bars = vm.chart.bars;
  const last = bars.length - 1;
  const sourcesSum = sourcesTotal(vm.sources);
  const now = waterfallNow(vm.waterfall);
  const page = vm.payments.page;

  const steps = [
    {
      id: "start",
      label: t("p4.revenue.waterfall.start", { month: vm.waterfall.month }),
      value: formatRand(vm.waterfall.startCents),
    },
    {
      id: "new",
      label: t("p4.revenue.waterfall.newClients"),
      value: formatRandSigned(vm.waterfall.newClientsCents),
      style: UP,
    },
    {
      id: "addOns",
      label: t("p4.revenue.waterfall.addOns"),
      value: formatRandSigned(vm.waterfall.addOnsCents),
      style: UP,
    },
    {
      id: "cancelled",
      label: t("p4.revenue.waterfall.cancelled"),
      value: formatRandSigned(-vm.waterfall.cancelledCents),
      style: DOWN,
    },
    { id: "now", label: t("p4.revenue.waterfall.now"), value: formatRand(now) },
  ];

  const source = (
    id: string,
    name: ReactNode,
    clients: number,
    cents: number,
    tone: "strong" | "ink",
    label: string,
  ) => (
    <div key={id} style={SOURCE}>
      <div style={SOURCE_LINE}>
        <b>
          {name}{" "}
          <span style={SOURCE_COUNT}>
            {tCount("p4.revenue.sources.clients", clients)}
          </span>
        </b>
        <b>{formatRand(cents)}</b>
      </div>
      <ProgressBar
        value={percentOf(cents, sourcesSum)}
        label={label}
        tone={tone}
      />
    </div>
  );

  const cycleCard = (
    id: CycleCardId,
    label: string,
    cents: number,
    suffix: string,
  ) => (
    // The tile is a link (it has an href and takes the keyboard like any link: Enter clicks it, and the click reaches this
    // slot). The library's link tile takes no click handler of its own, so the slot listens and hands a plain left click up.
    // biome-ignore lint/a11y/useKeyWithClickEvents lint/a11y/noStaticElementInteractions: the link inside is the keyboard target; its click bubbles here
    <div key={id} style={CARD_SLOT} onClick={navigateClick(id, onOpenCycle)}>
      <StatTile
        tone="outlined"
        label={label}
        value={formatRand(cents)}
        valueSuffix={suffix}
        href={`#revenue/${id}`}
      />
    </div>
  );

  const paymentCells = (row: PaymentRowVm) => ({
    date: row.date,
    client: <b style={BLOCK}>{row.client}</b>,
    for: paymentForText(row.for),
    amount: formatRand(row.cents),
    method: t(METHOD_KEY[row.method]),
    status: (
      <Badge tone={STATUS_TONE[row.status]} inline>
        {t(`p4.revenue.payments.status.${row.status}`)}
      </Badge>
    ),
    action:
      row.status === "paid" ? (
        <GuardedButton
          label={t("p4.revenue.payments.invoice")}
          forName={`${row.client}, ${row.date}`}
          logLabel="Invoice"
          failedText={t("p4.revenue.payments.invoiceFailed")}
          onRun={() => onInvoice?.(row.id)}
        />
      ) : (
        <Button
          size="admin-34"
          variant="secondary"
          href={`#revenue/payments/${row.id}`}
          onClick={navigateClick(row.id, onOpenPayment)}
        >
          {t("p4.revenue.payments.open")}
          <VisuallyHidden>{`${row.client}, ${row.date}`}</VisuallyHidden>
        </Button>
      ),
  });

  return (
    <AdminShell
      nav={<AdminNav active="revenue" counts={{ needs: vm.needsCount }} />}
    >
      <RevenueHeader
        active="overview"
        period={vm.period}
        onChoosePeriod={onChoosePeriod}
        onExport={onExport}
        onTab={onTab}
      />
      <StatTileRow>
        <StatTile
          label={t("p4.revenue.tiles.monthlyMoney")}
          value={formatRand(vm.monthlyMoney.cents)}
          caption={changeCaption(vm)}
        />
        <StatTile
          label={t("p4.revenue.tiles.collected")}
          value={formatRand(collected)}
          caption={t("p4.revenue.tiles.collectedCaption", {
            run: formatRand(vm.lastRun.cents),
            date: vm.lastRun.dateShort,
            since: formatRand(vm.sinceLastRun.cents),
          })}
        />
        <StatTile
          label={t("p4.revenue.tiles.nextRun", { date: vm.nextRun.dateLabel })}
          value={formatRand(vm.nextRun.cents)}
          caption={tCount(
            "p4.revenue.tiles.nextRunCaption",
            vm.nextRun.clients,
          )}
        />
        <StatTile
          label={t("p4.revenue.tiles.failed")}
          value={formatRand(vm.failed.cents)}
          caption={
            <span style={DOWN}>
              {tCount("p4.revenue.tiles.failedCaption", vm.failed.clients)}
            </span>
          }
        />
        <StatTile
          label={t("p4.revenue.tiles.youKeep")}
          value={formatRand(vm.youKeepCents)}
          caption={t("p4.revenue.tiles.youKeepCaption")}
        />
      </StatTileRow>
      <div style={{ ...ROW, alignItems: "stretch" }}>
        <div style={CHART_CELL}>
          <Card title={t("p4.revenue.chart.title")}>
            <div style={CONTROLS}>
              <Segmented
                surface="admin"
                label={t("p4.revenue.chart.rangeLabel")}
                value={vm.chart.range}
                options={REVENUE_RANGES.map((value) => ({
                  value,
                  label: t(`p4.revenue.chart.range.${value}`),
                }))}
                onChange={(value) => onRange?.(value as RevenueRange)}
              />
              <Segmented
                surface="admin"
                label={t("p4.revenue.chart.grainLabel")}
                value={vm.chart.grain}
                options={REVENUE_GRAINS.map((value) => ({
                  value,
                  label: t(`p4.revenue.chart.grain.${value}`),
                }))}
                onChange={(value) => onGrain?.(value as RevenueGrain)}
              />
            </div>
            <MonthBars
              bars={bars.map((bar) => ({
                label: bar.label,
                period: bar.period,
                value: bar.cents,
                valueLabel: formatRandCompact(bar.cents),
                text: formatRand(bar.cents),
              }))}
              max={chartMax(bars)}
              current={last}
              summary={t("p4.revenue.chart.summary", {
                from: bars[0]?.period ?? "",
                to: bars[last]?.period ?? "",
              })}
            />
            <div style={STEPS}>
              {steps.map((step) => (
                <div key={step.id} style={STEP}>
                  <span style={STEP_LABEL}>{step.label}</span>
                  <span style={{ ...STEP_VALUE, ...step.style }}>
                    {step.value}
                  </span>
                </div>
              ))}
            </div>
          </Card>
        </div>
        <div style={SOURCES_CELL}>
          <Card title={t("p4.revenue.sources.title")}>
            <div style={SOURCES}>
              {vm.sources.plans.map((plan) => {
                const name = t("p4.revenue.sources.plan", {
                  price: formatRand(plan.planCents),
                });
                return source(
                  plan.id,
                  name,
                  plan.clients,
                  plan.cents,
                  "strong",
                  name,
                );
              })}
              {source(
                "add-ons",
                t("p4.revenue.sources.addOns"),
                vm.sources.addOns.clients,
                vm.sources.addOns.cents,
                "strong",
                t("p4.revenue.sources.addOns"),
              )}
              <Divider />
              {vm.sources.channels.map((channel) =>
                source(
                  channel.id,
                  t(SOURCE_KEY[channel.id]),
                  channel.clients,
                  channel.cents,
                  "ink",
                  t(SOURCE_KEY[channel.id]),
                ),
              )}
            </div>
          </Card>
        </div>
      </div>
      <Card title={t("p4.revenue.cycle.title")}>
        <div style={CARDS}>
          {cycleCard(
            "last_run",
            t("p4.revenue.cycle.lastRun", { date: vm.lastRun.dateLabel }),
            vm.lastRun.cents,
            tCount("p4.revenue.cycle.fromClients", vm.lastRun.clients),
          )}
          {cycleCard(
            "since",
            t("p4.revenue.cycle.since"),
            vm.sinceLastRun.cents,
            tCount("p4.revenue.cycle.newClients", vm.sinceLastRun.newClients),
          )}
          {cycleCard(
            "failed",
            t("p4.revenue.cycle.failedOn", { date: vm.lastRun.dateLabel }),
            vm.failed.cents,
            tCount("p4.revenue.cycle.clients", vm.failed.clients),
          )}
          {cycleCard(
            "next_run",
            t("p4.revenue.cycle.nextRun", { date: vm.nextRun.dateLabel }),
            vm.nextRun.cents,
            tCount("p4.revenue.cycle.dueFrom", vm.nextRun.clients),
          )}
        </div>
      </Card>
      <div style={{ ...ROW, alignItems: "flex-start" }}>
        <div style={FAILED_CELL}>
          <Card
            title={t("p4.revenue.failed.title")}
            action={
              <Button
                size="admin-34"
                variant="secondary"
                href="#revenue/leaving"
                onClick={navigateClick("failed", (_id, event) =>
                  onSeeFailed?.(event),
                )}
              >
                {t("p4.revenue.failed.seeAll", { count: vm.failed.clients })}
              </Button>
            }
          >
            <div style={CARDS}>
              {FAILED_STAGES.map((stage) => (
                // biome-ignore lint/a11y/useKeyWithClickEvents lint/a11y/noStaticElementInteractions: the link inside is the keyboard target; its click bubbles here
                <div
                  key={stage}
                  style={CARD_SLOT}
                  onClick={navigateClick(stage, onOpenFailedStage)}
                >
                  <StatTile
                    tone="outlined"
                    label={t(`p4.revenue.failed.stage.${stage}`)}
                    value={vm.failed.stages[stage].count}
                    valueSuffix={formatRand(vm.failed.stages[stage].cents)}
                    href={`#revenue/failed/${stage}`}
                  />
                </div>
              ))}
            </div>
          </Card>
        </div>
        <div style={OUT_CELL}>
          <Card
            title={t("p4.revenue.out.title")}
            action={
              <Button
                size="admin-34"
                variant="secondary"
                href="#entrepreneurs"
                onClick={navigateClick("payouts", (_id, event) =>
                  onSeePayouts?.(event),
                )}
              >
                {t("p4.revenue.out.seePayouts")}
              </Button>
            }
          >
            <FactRows
              rows={[
                {
                  id: "commission",
                  label: t("p4.revenue.out.commission"),
                  value: formatRand(vm.goingOut.commissionCents),
                },
                {
                  id: "support",
                  label: t("p4.revenue.out.supportPay"),
                  value: formatRand(vm.goingOut.supportPayCents),
                },
                {
                  id: "credits",
                  label: t("p4.revenue.out.friendCredits"),
                  value: formatRand(vm.goingOut.friendCreditsCents),
                },
              ]}
            />
          </Card>
        </div>
      </div>
      <Card title={t("p4.revenue.years.title")}>
        <Table
          label={t("p4.revenue.years.title")}
          columns={[
            {
              key: "year",
              header: t("p4.revenue.years.columns.year"),
              rowHeader: true,
            },
            {
              key: "collected",
              header: t("p4.revenue.years.columns.collected"),
              align: "right",
            },
            {
              key: "monthly",
              header: t("p4.revenue.years.columns.monthly"),
              align: "right",
            },
            {
              key: "clients",
              header: t("p4.revenue.years.columns.clients"),
              align: "right",
            },
            {
              key: "joined",
              header: t("p4.revenue.years.columns.joined"),
              align: "right",
            },
            {
              key: "left",
              header: t("p4.revenue.years.columns.left"),
              align: "right",
            },
            {
              key: "stayed",
              header: t("p4.revenue.years.columns.stayed"),
              align: "right",
            },
          ]}
          rows={vm.years.map((row) => ({
            id: String(row.year),
            cells: {
              year: (
                <>
                  <b style={BLOCK}>{row.year}</b>
                  {row.inProgress ? (
                    <span style={NOTE}>{t("p4.revenue.years.soFar")}</span>
                  ) : null}
                </>
              ),
              collected: formatRand(row.collectedCents),
              monthly: formatRand(row.monthlyEndCents),
              clients: row.clientsEnd,
              joined: row.joined,
              left: row.left,
              stayed: `${row.stayedPercent}%`,
            },
          }))}
        />
      </Card>
      <Card>
        <div style={FILTERS}>
          {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
          <div
            role="group"
            aria-label={t("p4.revenue.payments.filterLabel")}
            style={CHIPS}
          >
            {PAYMENT_FILTERS.map((filter) => (
              <FilterChip
                key={filter}
                label={t(FILTER_KEY[filter])}
                count={vm.payments.counts[filter]}
                selected={vm.payments.filter === filter}
                onChange={() => {
                  if (vm.payments.filter !== filter) onFilter?.(filter);
                }}
              />
            ))}
          </div>
          <div style={SEARCH}>
            <SearchField
              ariaLabel={t("p4.revenue.payments.searchLabel")}
              placeholder={t("p4.revenue.payments.searchPlaceholder")}
              value={vm.payments.search}
              onChange={(text) => onSearch?.(text)}
              inputWidth={180}
            />
            <DropdownTrigger
              label={t("p4.revenue.payments.planLabel")}
              onClick={() => onChoosePlan?.()}
            >
              {vm.payments.plan ?? t("p4.revenue.payments.anyPlan")}
            </DropdownTrigger>
            <DropdownTrigger
              label={t("p4.revenue.payments.methodLabel")}
              onClick={() => onChooseMethod?.()}
            >
              {vm.payments.method
                ? t(METHOD_KEY[vm.payments.method])
                : t("p4.revenue.payments.anyMethod")}
            </DropdownTrigger>
          </div>
        </div>
        <Table
          label={t("p4.revenue.payments.tableLabel")}
          columns={[
            { key: "date", header: t("p4.revenue.payments.columns.date") },
            { key: "client", header: t("p4.revenue.payments.columns.client") },
            { key: "for", header: t("p4.revenue.payments.columns.for") },
            {
              key: "amount",
              header: t("p4.revenue.payments.columns.amount"),
              align: "right",
            },
            { key: "method", header: t("p4.revenue.payments.columns.method") },
            { key: "status", header: t("p4.revenue.payments.columns.status") },
            {
              key: "action",
              header: t("p4.revenue.payments.columns.action"),
              hideHeader: true,
              align: "right",
            },
          ]}
          rows={vm.payments.rows.map((row) => ({
            id: row.id,
            cells: paymentCells(row),
          }))}
        />
        <ListPager
          from={page.from}
          to={page.to}
          total={page.total}
          hasPrevious={page.previousCursor !== null}
          hasNext={page.nextCursor !== null}
          onPrevious={() =>
            page.previousCursor !== null && onPage?.(page.previousCursor)
          }
          onNext={() => page.nextCursor !== null && onPage?.(page.nextCursor)}
        />
      </Card>
    </AdminShell>
  );
}
