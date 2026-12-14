import { t } from "@signal-story/i18n";
import type {
  PipelineBoardJson,
  PipelineCampaignJson,
  PipelineCardJson,
  PipelineColumnJson,
  PipelineStageName,
} from "../api/pipelineTypes.ts";
import {
  PIPELINE_STAGES,
  type PipelineCampaignVm,
  type PipelineCardVm,
  type PipelineColumnVm,
  type PipelineStopReason,
  type PipelineStuckKind,
  type PipelineVm,
} from "../screens/Pipeline.vm.ts";

// The relay's board made into the Pipeline screen's view model. Pure: the clock is a parameter.

/** The industry's name from its id; the app passes the taxonomy's lookup, a test none. */
export type IndustryName = (id: string | null) => string | undefined;

const STOP_REASONS: readonly PipelineStopReason[] = [
  "offerNotAnswered",
  "openedNotPaid",
  "previewNotOpened",
];
const STUCK_KINDS: readonly PipelineStuckKind[] = [
  "offerIgnored",
  "previewUnopened",
  "openedQuiet",
];

const DAY_MS = 86_400_000;

/** "today", "yesterday" or "3 days ago", by Johannesburg calendar day (UTC+2, no daylight saving). */
export function ageWords(since: string, now: Date): string {
  const offset = 2 * 3_600_000;
  const day = (ms: number) => Math.floor((ms + offset) / DAY_MS);
  const days = Math.max(0, day(now.getTime()) - day(Date.parse(since)));
  if (days === 0) return t("admin.pipeline-wire.age.today");
  if (days === 1) return t("admin.pipeline-wire.age.yesterday");
  return t("admin.pipeline-wire.age.days", { count: days });
}

export function cardVm(
  card: PipelineCardJson,
  now: Date,
  industry: IndustryName,
): PipelineCardVm {
  const when = ageWords(card.stageChangedAt, now);
  return {
    id: card.id,
    name: card.name,
    sub: [industry(card.industryId) ?? card.industryId, card.location]
      .filter(Boolean)
      .join(", "),
    note: card.stuck
      ? t("admin.pipeline-wire.note.stuck", { when })
      : t("admin.pipeline-wire.note.moved", { when }),
  };
}

export function columnVm(
  column: PipelineColumnJson,
  now: Date,
  industry: IndustryName,
): PipelineColumnVm {
  return {
    stage: column.stage,
    count: column.count,
    hidden: Math.max(0, column.count - column.cards.length),
    ...(column.moveOnPercent !== null
      ? { movePercent: column.moveOnPercent }
      : {}),
    ...(column.stuck ? { stuck: column.stuck } : {}),
    cards: column.cards.map((card) => cardVm(card, now, industry)),
  };
}

function campaignVm(row: PipelineCampaignJson): PipelineCampaignVm {
  return {
    id: row.id ?? "none",
    name: row.name ?? t("admin.pipeline-wire.cameToUs"),
    sub: row.place ?? "",
    found: row.found,
    offersSent: row.offersSent,
    buildItPercent: row.buildItPercent,
    previews: row.previews,
    paying: row.paying,
    offerToPayingPercent: row.offerToPayingPercent,
    costPerClient: row.costPerClient,
  };
}

/** The board's screen view model from `GET /api/ss/pipeline`. */
export function pipelineVm(
  board: PipelineBoardJson,
  now: Date,
  industry: IndustryName,
): PipelineVm {
  const byStage = new Map(board.columns.map((c) => [c.stage, c]));
  return {
    filters: [
      { id: "range", label: t("admin.pipeline-wire.filters.range") },
      { id: "campaign", label: t("admin.pipeline-wire.filters.campaign") },
      { id: "owner", label: t("admin.pipeline-wire.filters.owner") },
    ],
    total: board.inPipeline,
    monthlyValue: Math.round(board.monthlyValueCents / 100),
    columns: PIPELINE_STAGES.flatMap((stage) => {
      const column = byStage.get(stage);
      return column ? [columnVm(column, now, industry)] : [];
    }),
    whereTheyStop: board.whereTheyStop.flatMap((row) =>
      (STOP_REASONS as readonly string[]).includes(row.reason)
        ? [{ reason: row.reason as PipelineStopReason, percent: row.percent }]
        : [],
    ),
    stuck: board.stuck.flatMap((row) =>
      (STUCK_KINDS as readonly string[]).includes(row.kind)
        ? [{ kind: row.kind as PipelineStuckKind, count: row.count }]
        : [],
    ),
    campaigns: board.byCampaign.map(campaignVm),
    // The Keeping clients block comes with its own phase.
    keeping: null,
  };
}

/** The stage a card is in on this board, or `undefined` when the board does not hold it (it is beyond the five shown). */
export function stageOfCard(
  board: PipelineBoardJson,
  id: string,
): PipelineStageName | undefined {
  return board.columns.find((c) => c.cards.some((card) => card.id === id))
    ?.stage;
}

/** The words for a refusal of a move, by the relay's code; `undefined` for a code with none (the board's own line stands). */
export function refusalWords(code: string): string | undefined {
  switch (code) {
    case "paying_needs_payment":
    case "paying_is_owned_by_billing":
    case "same_stage":
    case "stage_changed":
      return t(`admin.pipeline-wire.refused.${code}`);
    default:
      return undefined;
  }
}
