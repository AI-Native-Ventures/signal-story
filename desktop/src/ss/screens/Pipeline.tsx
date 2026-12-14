import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Button,
  Card,
  DropdownTrigger,
  HairlineRow,
  Heatmap,
  PageTitle,
  SectionTitle,
  StatTile,
  Table,
} from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";
import { PipelineBoard } from "./PipelineBoard.tsx";
import type {
  PipelineFilterId,
  PipelineKeepingVm,
  PipelineStage,
  PipelineVm,
} from "./Pipeline.vm.ts";
import { count, heatLevel, percentOneDecimal, rand } from "./pipelineFormat.ts";

// admin/Pipeline: the board of where every business stands, then what the numbers say. Everything but the kanban
// (PipelineBoard.tsx) is library components; the arrangements below (rows of cards that wrap, the wrapper that gives a
// tile its flex basis) are layout only, from tokens and the board's literal sizes. Scanned by tools/pixel/ss-screen-rules.mjs.

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const TITLE_BOX: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const FILTERS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const SECTION_HEAD: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
};
const HEADER_LINE: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const WRAP_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const TILE_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const STACK: CSSProperties = { display: "flex", flexDirection: "column" };
const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };
const STRONG: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const SUB: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const DANGER: CSSProperties = { color: "var(--ss-color-danger)" };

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

/** Label and figure rows inside a card, a hairline under each but the last. */
function FactRows({
  rows,
}: {
  rows: { id: string; label: string; value: string }[];
}) {
  return (
    <div style={STACK}>
      {rows.map((row, index) => (
        <HairlineRow
          key={row.id}
          surface="admin"
          ruled={index < rows.length - 1}
        >
          <span style={MUTED}>{row.label}</span>
          <span style={STRONG}>{row.value}</span>
        </HairlineRow>
      ))}
    </div>
  );
}

function Keeping({ keeping }: { keeping: PipelineKeepingVm }) {
  const { atRisk } = keeping;
  const atRiskTotal = atRisk.failed + atRisk.quiet + atRisk.cancelling;
  const leftCaption = t(`pipeline.keeping.left.${keeping.leftTrend}`, {
    month: keeping.previousMonth,
  });
  return (
    <>
      <div style={SECTION_HEAD}>
        <SectionTitle>{t("pipeline.keeping.title")}</SectionTitle>
      </div>
      <div style={{ ...WRAP_ROW, alignItems: "stretch" }}>
        <Slot basis={200}>
          <StatTile
            label={t("pipeline.keeping.stayed.label")}
            value={`${keeping.stayedPercent}%`}
            caption={t("pipeline.keeping.stayed.caption", {
              left: keeping.leftCount,
              total: keeping.totalClients,
            })}
          />
        </Slot>
        <Slot basis={200}>
          <StatTile
            label={t("pipeline.keeping.left.label")}
            value={`${keeping.leftPercent}%`}
            caption={leftCaption}
          />
        </Slot>
        <Slot basis={200}>
          <StatTile
            label={t("pipeline.keeping.stillHere.label")}
            value={`${keeping.stillHerePercent}%`}
            caption={t("pipeline.keeping.stillHere.caption", {
              kept: keeping.stillHereCount,
              total: keeping.stillHereOf,
            })}
          />
        </Slot>
        <Slot basis={200}>
          <StatTile
            label={t("pipeline.keeping.collected")}
            value={rand(keeping.collectedPerClient)}
          />
        </Slot>
        <Slot basis={200}>
          <StatTile
            label={t("pipeline.keeping.atRisk.label")}
            value={atRiskTotal}
            caption={
              <span style={DANGER}>
                {t("pipeline.keeping.atRisk.caption", {
                  failed: atRisk.failed,
                  quiet: atRisk.quiet,
                  cancelling: atRisk.cancelling,
                })}
              </span>
            }
          />
        </Slot>
      </div>
      <div style={WRAP_ROW}>
        <Slot basis={560} grow={3}>
          <Card title={t("pipeline.keeping.cohorts.title")}>
            <Heatmap
              label={t("pipeline.keeping.cohorts.label")}
              rowHeader={t("pipeline.keeping.cohorts.joinedIn")}
              countHeader={t("pipeline.keeping.cohorts.clients")}
              columns={[1, 2, 3, 4, 5, 6].map((n) =>
                t("pipeline.keeping.cohorts.month", { n }),
              )}
              rows={keeping.cohorts.map((cohort) => ({
                id: cohort.id,
                label: cohort.month,
                count: cohort.clients,
                cells: cohort.months.map((percent) =>
                  percent === null
                    ? null
                    : { text: `${percent}%`, level: heatLevel(percent) },
                ),
              }))}
            />
          </Card>
        </Slot>
        <div
          style={{
            ...STACK,
            flex: "1 1 300px",
            minWidth: 0,
            gap: "var(--ss-space-16)",
          }}
        >
          <Card title={t("pipeline.keeping.whyTheyLeft.title")}>
            <FactRows
              rows={keeping.whyTheyLeft.map((row) => ({
                id: row.reason,
                label: t(`pipeline.keeping.whyTheyLeft.reasons.${row.reason}`),
                value: String(row.count),
              }))}
            />
          </Card>
          <Card
            title={t("pipeline.keeping.atRisk.title")}
            action={
              <Button size="admin-34" variant="secondary" href="#clients">
                {t("pipeline.keeping.atRisk.seeAll", { count: atRiskTotal })}
              </Button>
            }
          >
            <FactRows
              rows={[
                {
                  id: "failed",
                  label: t("pipeline.keeping.atRisk.failed"),
                  value: String(atRisk.failed),
                },
                {
                  id: "quiet",
                  label: t("pipeline.keeping.atRisk.quiet"),
                  value: String(atRisk.quiet),
                },
                {
                  id: "cancelling",
                  label: t("pipeline.keeping.atRisk.cancelling"),
                  value: String(atRisk.cancelling),
                },
              ]}
            />
          </Card>
        </div>
      </div>
    </>
  );
}

export type PipelineScreenProps = {
  vm: PipelineVm;
  /**
   * Called when a card is moved to another stage, by drag, by its stage buttons or by keyboard. The card shows in the
   * new stage at once; if this rejects it goes back where it was and a notice says so.
   */
  onMove?: (businessId: string, toStage: PipelineStage) => Promise<void>;
  /** A filter button was pressed. */
  onFilter?: (filter: PipelineFilterId) => void;
  /** A card was opened (click, or Enter on the focused card). */
  onOpenCard?: (businessId: string) => void;
};

/** The admin Pipeline page. The three blocks after the board draw only when the view model has them. */
export function PipelineScreen({
  vm,
  onMove,
  onFilter,
  onOpenCard,
}: PipelineScreenProps) {
  const stop = vm.whereTheyStop ?? [];
  const stuck = vm.stuck ?? [];
  return (
    <AdminShell
      nav={<AdminNav active="pipeline" counts={{ needs: vm.needsAPerson }} />}
    >
      <div style={HEAD}>
        <div style={TITLE_BOX}>
          <PageTitle surface="admin">{t("pipeline.title")}</PageTitle>
        </div>
        <div style={FILTERS}>
          {vm.filters.map((filter) => (
            <DropdownTrigger
              key={filter.id}
              onClick={() => onFilter?.(filter.id)}
            >
              {filter.label}
            </DropdownTrigger>
          ))}
        </div>
      </div>
      <div style={SECTION_HEAD}>
        <SectionTitle>{t("pipeline.gettingClients")}</SectionTitle>
        <span style={HEADER_LINE}>
          {t("pipeline.header", {
            count: vm.total,
            worth: rand(vm.monthlyValue),
          })}
        </span>
      </div>
      <PipelineBoard
        columns={vm.columns}
        onMove={onMove}
        onOpenCard={onOpenCard}
      />
      {stop.length > 0 || stuck.length > 0 ? (
        <div style={WRAP_ROW}>
          {stop.length > 0 ? (
            <Slot basis={320}>
              <Card title={t("pipeline.whereTheyStop.title")}>
                <FactRows
                  rows={stop.map((row) => ({
                    id: row.reason,
                    label: t(`pipeline.whereTheyStop.reasons.${row.reason}`),
                    value: t("pipeline.whereTheyStop.value", {
                      percent: row.percent,
                    }),
                  }))}
                />
              </Card>
            </Slot>
          ) : null}
          {stuck.length > 0 ? (
            <Slot basis={480} grow={2}>
              <Card
                title={t("pipeline.stuck.title")}
                action={
                  <Button
                    size="admin-34"
                    variant="secondary"
                    href="#entrepreneurs"
                  >
                    {t("pipeline.stuck.queue")}
                  </Button>
                }
              >
                <div style={TILE_ROW}>
                  {stuck.map((tile) => (
                    <Slot key={tile.kind} basis={130}>
                      <StatTile
                        tone="outlined"
                        href={`#stuck-${tile.kind}`}
                        label={t(`pipeline.stuck.items.${tile.kind}`)}
                        value={tile.count}
                      />
                    </Slot>
                  ))}
                </div>
              </Card>
            </Slot>
          ) : null}
        </div>
      ) : null}
      {vm.campaigns.length > 0 ? (
        <Card
          title={t("pipeline.campaigns.title")}
          action={
            <Button size="admin-34" variant="secondary" href="#campaigns">
              {t("pipeline.campaigns.all")}
            </Button>
          }
        >
          <Table
            label={t("pipeline.campaigns.label")}
            columns={[
              {
                key: "campaign",
                header: t("pipeline.campaigns.columns.campaign"),
                rowHeader: true,
              },
              {
                key: "found",
                header: t("pipeline.campaigns.columns.found"),
                align: "right",
              },
              {
                key: "offersSent",
                header: t("pipeline.campaigns.columns.offersSent"),
                align: "right",
              },
              {
                key: "buildIt",
                header: t("pipeline.campaigns.columns.buildIt"),
                align: "right",
              },
              {
                key: "previews",
                header: t("pipeline.campaigns.columns.previews"),
                align: "right",
              },
              {
                key: "paying",
                header: t("pipeline.campaigns.columns.paying"),
                align: "right",
              },
              {
                key: "offerToPaying",
                header: t("pipeline.campaigns.columns.offerToPaying"),
                align: "right",
              },
              {
                key: "costPerClient",
                header: t("pipeline.campaigns.columns.costPerClient"),
                align: "right",
              },
            ]}
            rows={vm.campaigns.map((row) => ({
              id: row.id,
              cells: {
                campaign: (
                  <>
                    <span style={NAME}>{row.name}</span>
                    <span style={SUB}>{row.sub}</span>
                  </>
                ),
                found: count(row.found),
                offersSent:
                  row.offersSent === null
                    ? t("pipeline.campaigns.none")
                    : count(row.offersSent),
                buildIt:
                  row.buildItPercent === null
                    ? ""
                    : percentOneDecimal(row.buildItPercent),
                previews: row.previews === null ? "" : count(row.previews),
                paying: row.paying === null ? "" : count(row.paying),
                offerToPaying:
                  row.offerToPayingPercent === null
                    ? ""
                    : percentOneDecimal(row.offerToPayingPercent),
                costPerClient:
                  row.costPerClient === null ? "" : rand(row.costPerClient),
              },
            }))}
          />
        </Card>
      ) : null}
      {vm.keeping ? <Keeping keeping={vm.keeping} /> : null}
    </AdminShell>
  );
}
