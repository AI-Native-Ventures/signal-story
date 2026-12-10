import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Card,
  Icon,
  LineChart,
  PageTitle,
  ProgressBar,
  SearchField,
  StatTile,
  TextLink,
  linkProps,
} from "@signal-story/ui";
import { type CSSProperties, type ReactNode, useMemo, useState } from "react";
import { formatRand } from "../shared/money.ts";
import { tCount } from "./countText.ts";
import {
  type HomeVm,
  barPercent,
  chartDayTicks,
  chartScale,
  stayedPercent,
  toGo,
  usualOutOfTen,
} from "./Home.vm.ts";
import {
  AgentsCard,
  CardNote,
  ComingUpCard,
  EntrepreneursCard,
  FunnelCard,
  type HomeGo,
  type HomeTarget,
  NeedsCard,
  NewestClientsCard,
  SendingCard,
  linkFor,
} from "./HomeParts.tsx";
import { ordinalDay } from "./ordinalDay.ts";

// admin/Main: Home. The greeting and the day's date, the six figure tiles, the month's new revenue, what needs a person,
// found to paying, WhatsApp sending, what the agents did, the entrepreneurs, and the right-hand column (the road to the
// goal, coming up, quick actions, newest clients, add-ons). A pure screen: the parts a role may not see (`money` and the
// rest that are `null`) are not drawn, and nothing is computed from the clock here, the server words the time and date.
// Library parts and tokens only (scripts/ss-screen-rules.mjs).

export type HomeScreenProps = {
  vm: HomeVm;
  /** A link on the page was followed with a plain left click. The parent decides where each target goes. */
  onGo?: HomeGo;
  /** Link targets that are not open on this build (held sections on a release build): drawn switched off. */
  unavailable?: ReadonlySet<HomeTarget>;
  /** Enter was pressed in the search box, with its text (trimmed, not empty). */
  onSearch?: (text: string) => void;
};

const HEADER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const HEADING: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-2)",
};
const SUBTITLE: CSSProperties = {
  fontSize: "var(--ss-type-admin-body-size)",
  color: "var(--ss-color-muted)",
};
const TILES: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const TILE_SLOT: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  flex: "1 1 18.75rem",
  minWidth: 0,
};
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const MAIN_COLUMN: CSSProperties = {
  flex: "3 1 35rem",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const SIDE_COLUMN: CSSProperties = {
  flex: "1 1 18.75rem",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const QUICK_LINK: CSSProperties = {
  // The board sizes the 36 and the 14 either side as content, the 1.5 line outside them.
  boxSizing: "content-box",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  height: 36,
  padding: "0 var(--ss-space-14)",
  borderRadius: "var(--ss-admin-button-quiet-border-radius)",
  border: "1.5px solid var(--ss-color-hairline)",
  fontSize: "var(--ss-admin-button-quiet-font-size)",
  fontWeight: "var(--ss-admin-button-quiet-font-weight)",
  color: "var(--ss-color-ink)",
  textDecoration: "none",
};
const QUICK_CHEVRON: CSSProperties = {
  display: "flex",
  color: "var(--ss-color-muted)",
};
const QUICK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};

function Tile({ children }: { children: ReactNode }) {
  return <div style={TILE_SLOT}>{children}</div>;
}

/** The revenue line's labels, from the points. Amounts are in rand as the board words them. */
function RevenueCard({
  chart,
}: {
  chart: NonNullable<HomeVm["revenueChart"]>;
}) {
  const { points } = chart;
  const lastPoint = points[points.length - 1];
  const firstPoint = points[0];
  const today = lastPoint?.day ?? 1;
  const max = points.reduce((most, p) => Math.max(most, p.cents), 0);
  const scale = chartScale(max);
  const amount = (cents: number) => formatRand(cents);
  const summary =
    points.length <= 1
      ? t("home.chart.summaryOne", {
          month: chart.month,
          last: amount(lastPoint?.cents ?? 0),
        })
      : t("home.chart.summary", {
          month: chart.month,
          first: amount(firstPoint?.cents ?? 0),
          last: amount(lastPoint?.cents ?? 0),
          day: ordinalDay(today),
        });
  return (
    <Card
      title={t("home.chart.title")}
      action={
        <CardNote>{t("home.chart.subtitle", { month: chart.month })}</CardNote>
      }
    >
      <LineChart
        points={points.map((p) => ({
          value: p.cents,
          label: t("home.chart.day", { day: p.day, month: chart.month }),
          text: t("home.chart.point", { amount: amount(p.cents) }),
        }))}
        days={chart.days}
        max={scale.topCents}
        yTicks={[0, 1, 2, 3, 4].map((step) => ({
          value: step * scale.stepCents,
          label: amount(step * scale.stepCents),
        }))}
        xTicks={chartDayTicks(chart.days).map((day) => ({
          day,
          label: String(day),
        }))}
        mark={t("home.chart.mark", { amount: amount(lastPoint?.cents ?? 0) })}
        summary={summary}
        labelHeading={t("home.chart.dayHeading")}
        valueHeading={t("home.chart.valueHeading")}
      />
    </Card>
  );
}

export function HomeScreen({
  vm,
  onGo,
  unavailable,
  onSearch,
}: HomeScreenProps) {
  const links = useMemo(() => ({ go: onGo, unavailable }), [onGo, unavailable]);
  const [search, setSearch] = useState("");
  const { clients, money, pipeline } = vm;
  const stayed = stayedPercent(clients);
  const churn = stayed === null ? 0 : 100 - stayed;
  const greeting = t(`home.greeting.${vm.period}`, { name: vm.firstName });
  const subtitle =
    vm.needsCount === 0
      ? t("home.subtitle.none", { date: vm.dateLabel })
      : vm.needsCount === 1
        ? t("home.subtitle.needsOne", { date: vm.dateLabel })
        : t("home.subtitle.needs", {
            date: vm.dateLabel,
            count: vm.needsCount,
          });
  const owed = money?.owedCents ?? 0;
  const find = linkFor("find", links);
  const add = linkFor("addEntrepreneur", links);
  const prices = linkFor("prices", links);
  const noAddOn = linkFor("noAddOn", links);

  return (
    <AdminShell
      nav={<AdminNav active="home" counts={{ needs: vm.needsCount }} />}
    >
      <div style={HEADER}>
        <div style={HEADING}>
          <PageTitle surface="admin">{greeting}</PageTitle>
          <span style={SUBTITLE}>{subtitle}</span>
        </div>
        <search>
          <form
            onSubmit={(event) => {
              event.preventDefault();
              const text = search.trim();
              if (text !== "") onSearch?.(text);
            }}
          >
            <SearchField
              ariaLabel={t("home.search.label")}
              placeholder={t("home.search.placeholder")}
              size={44}
              inputWidth={220}
              value={search}
              onChange={setSearch}
            />
          </form>
        </search>
      </div>

      <div style={TILES}>
        <Tile>
          <StatTile
            label={t("home.tiles.paying.label")}
            value={clients.paying}
            caption={t("home.tiles.paying.caption", {
              goal: clients.goal,
              joined: clients.joinedThisMonth,
            })}
          >
            <ProgressBar
              value={barPercent(clients.paying, clients.goal)}
              label={t("home.tiles.paying.bar", {
                count: clients.paying,
                goal: clients.goal,
              })}
            />
          </StatTile>
        </Tile>
        {money === null ? null : (
          <>
            <Tile>
              <StatTile
                label={t("home.tiles.monthly.label")}
                value={formatRand(money.monthlyCents)}
                caption={t("home.tiles.monthly.caption", {
                  plans: formatRand(money.plansCents),
                  addOns: formatRand(money.addOnsCents),
                })}
              />
            </Tile>
            <Tile>
              <StatTile
                label={t("home.tiles.keep.label")}
                value={formatRand(money.monthlyCents - owed)}
                caption={t("home.tiles.keep.caption", {
                  owed: formatRand(owed),
                })}
              />
            </Tile>
          </>
        )}
        <Tile>
          <StatTile
            label={t("home.tiles.pipeline.label")}
            value={tCount("home.tiles.pipeline.value", pipeline.count)}
            caption={t("home.tiles.pipeline.caption")}
          />
        </Tile>
        {pipeline.worthCents === null ||
        pipeline.expectedCents === null ? null : (
          <Tile>
            <StatTile
              label={t("home.tiles.worth.label")}
              value={formatRand(pipeline.worthCents)}
              caption={t("home.tiles.worth.caption", {
                count: pipeline.count,
                plan: formatRand(pipeline.assumedPlanCents),
                expected: formatRand(pipeline.expectedCents),
                out: usualOutOfTen(pipeline.usualClosePercent),
              })}
            />
          </Tile>
        )}
        <Tile>
          <StatTile
            label={t("home.tiles.stayed.label")}
            value={
              stayed === null
                ? t("home.tiles.stayed.none")
                : t("home.tiles.stayed.value", { percent: stayed })
            }
            caption={
              stayed === null
                ? t("home.tiles.stayed.noneCaption")
                : t("home.tiles.stayed.caption", {
                    left: clients.leftThisMonth,
                    start: clients.monthStart,
                    churn,
                  })
            }
          />
        </Tile>
      </div>

      {vm.revenueChart === null ? null : (
        <RevenueCard chart={vm.revenueChart} />
      )}
      <NeedsCard rows={vm.needs} go={links} />
      <FunnelCard funnel={vm.funnel} />

      <div style={COLUMNS}>
        <div style={MAIN_COLUMN}>
          {vm.sending === null ? null : <SendingCard sending={vm.sending} />}
          <AgentsCard lines={vm.agentLines} go={links} />
          <EntrepreneursCard data={vm.entrepreneurs} go={links} />
        </div>
        <div style={SIDE_COLUMN}>
          <StatTile
            tone="dark"
            captionLast
            label={t("home.road.title", { goal: clients.goal })}
            value={clients.paying}
            valueSuffix={t("home.road.suffix", { goal: clients.goal })}
            caption={t("home.road.caption", {
              toGo: toGo(clients),
              joined: clients.joinedThisMonth,
              left: clients.leftThisMonth,
            })}
          >
            <ProgressBar
              track="dark"
              value={barPercent(clients.paying, clients.goal)}
              label={t("home.road.bar", {
                count: clients.paying,
                goal: clients.goal,
              })}
            />
          </StatTile>
          <ComingUpCard rows={vm.comingUp} />
          <Card title={t("home.quick.title")}>
            <div style={QUICK}>
              {[
                { link: find, label: t("home.quick.find") },
                { link: add, label: t("home.quick.add") },
                { link: prices, label: t("home.quick.change") },
              ].map(({ link, label }) => (
                <a
                  key={label}
                  style={
                    link.disabled
                      ? { ...QUICK_LINK, color: "var(--ss-color-faint)" }
                      : QUICK_LINK
                  }
                  {...linkProps({
                    href: link.href,
                    disabled: link.disabled,
                    onClick: link.onClick,
                  })}
                >
                  {label}
                  <span style={QUICK_CHEVRON}>
                    <Icon name="chevron-right" size={18} />
                  </span>
                </a>
              ))}
            </div>
          </Card>
          <NewestClientsCard rows={vm.newestClients} go={links} />
          {vm.addOns === null ? null : (
            <StatTile
              tone="attention"
              label={t("home.addOns.label")}
              value={formatRand(vm.addOns.monthlyCents)}
              valueSuffix={t("home.addOns.suffix")}
              caption={
                vm.addOns.mostPopular === null
                  ? t("home.addOns.captionNone")
                  : t("home.addOns.caption", {
                      count: vm.addOns.clientsWithAddOn,
                      clients: clients.paying,
                      name: vm.addOns.mostPopular,
                    })
              }
            >
              <TextLink
                href={noAddOn.href}
                disabled={noAddOn.disabled}
                onClick={noAddOn.onClick}
              >
                {t("home.addOns.link")}
              </TextLink>
            </StatTile>
          )}
        </div>
      </div>
    </AdminShell>
  );
}
