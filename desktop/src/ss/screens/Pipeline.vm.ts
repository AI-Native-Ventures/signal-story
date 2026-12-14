/** The seven stages of the board, left to right. The id is what `onMove` is called with. */
export const PIPELINE_STAGES = [
  "not_contacted",
  "offer_sent",
  "said_build_it",
  "preview_sent",
  "opened_not_paying",
  "paying",
  "lost",
] as const;

export type PipelineStage = (typeof PIPELINE_STAGES)[number];

/**
 * What `onMove` rejects with when the relay refused the move for a reason a person can read ("A card moves to Paying when
 * the payment arrives."). The board puts the card back and says that reason after its own line. Any other rejection puts
 * the card back with the board's line alone.
 */
export class MoveRefused extends Error {
  constructor(reason: string) {
    super(reason);
    this.name = "MoveRefused";
  }
}

/** One business on the board. `note` is the short line at the foot of the card ("Read 08:02", "Quiet 7 days"). */
export type PipelineCardVm = {
  id: string;
  name: string;
  sub: string;
  note: string;
};

/**
 * One column. `count` is every business in the stage; `cards` are the ones shown and `hidden` the rest (the "1,017 more"
 * link, none when 0). A column shows "N% move on" when `movePercent` is given, or "N joined this month" when
 * `joinedThisMonth` is, and "N stuck" when `stuck` is more than 0.
 */
export type PipelineColumnVm = {
  stage: PipelineStage;
  count: number;
  hidden: number;
  movePercent?: number;
  joinedThisMonth?: number;
  stuck?: number;
  cards: PipelineCardVm[];
};

/** The filter buttons above the board. `label` is the current choice, shown on the button. */
export type PipelineFilterId = "range" | "campaign" | "owner";
export type PipelineFilterVm = { id: PipelineFilterId; label: string };

export type PipelineStopReason =
  | "offerNotAnswered"
  | "openedNotPaid"
  | "previewNotOpened";
export type PipelineStuckKind =
  | "offerIgnored"
  | "previewUnopened"
  | "openedQuiet";

export type PipelineCampaignVm = {
  id: string;
  name: string;
  sub: string;
  found: number;
  /** Not counted for a source that is not a campaign ("Came to us"): drawn as "None". */
  offersSent: number | null;
  /** Percent, one decimal. Empty when not counted. */
  buildItPercent: number | null;
  /** The four figures below come with the payment phase: `null` until then, drawn empty. */
  previews: number | null;
  paying: number | null;
  offerToPayingPercent: number | null;
  /** Rand, whole. */
  costPerClient: number | null;
};

export type PipelineCohortVm = {
  id: string;
  /** The month they joined, as drawn ("July"). */
  month: string;
  clients: number;
  /** Percent still paying in month 1 to 6. `null`: that month has not happened yet. */
  months: (number | null)[];
};

export type PipelineLeaveReason =
  | "tooExpensive"
  | "closedBusiness"
  | "didNotUse";

/** The Keeping clients block. Absent (`null`) until there are clients: the page then draws none of it, and no gap. */
export type PipelineKeepingVm = {
  stayedPercent: number;
  leftCount: number;
  totalClients: number;
  leftPercent: number;
  /** How this month's leaving compares with last month's, and last month's name. */
  leftTrend: "same" | "higher" | "lower";
  previousMonth: string;
  stillHerePercent: number;
  stillHereCount: number;
  stillHereOf: number;
  /** Rand, whole. */
  collectedPerClient: number;
  atRisk: { failed: number; quiet: number; cancelling: number };
  cohorts: PipelineCohortVm[];
  whyTheyLeft: { reason: PipelineLeaveReason; count: number }[];
};

/**
 * The Pipeline screen's view model. `whereTheyStop`, `stuck` and `keeping` are optional blocks: each draws only when
 * present (and `stuck` or `whereTheyStop` only when it holds rows), so a young pipeline shows no empty cards.
 */
export type PipelineVm = {
  filters: PipelineFilterVm[];
  /** Businesses in the pipeline and what they are worth in rand a month: "53 in the pipeline, worth R26,500 a month". */
  total: number;
  monthlyValue: number;
  columns: PipelineColumnVm[];
  whereTheyStop?: { reason: PipelineStopReason; percent: number }[] | null;
  stuck?: { kind: PipelineStuckKind; count: number }[] | null;
  campaigns: PipelineCampaignVm[];
  keeping?: PipelineKeepingVm | null;
  /** The red count on the "Needs a person" link in the nav. */
  needsAPerson?: number;
};
