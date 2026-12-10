// admin/Payments (the Revenue Overview tab): the money in, what failed, what goes out, and every payment. Plain data. Money is
// whole cents. Dates and times are worded by the server in Africa/Johannesburg.

export type RevenueRange =
  | "twelve_months"
  | "this_year"
  | "last_year"
  | "all_time";
export const REVENUE_RANGES: readonly RevenueRange[] = [
  "twelve_months",
  "this_year",
  "last_year",
  "all_time",
];

export type RevenueGrain = "months" | "quarters" | "years";
export const REVENUE_GRAINS: readonly RevenueGrain[] = [
  "months",
  "quarters",
  "years",
];

/** One bar of the chart: the short name under it, the full period for the tip, and the money. */
export type RevenueBar = { label: string; period: string; cents: number };

/** What the monthly money was, step by step from the start of the month to now. All four are zero or more; cancelled is taken off. */
export type Waterfall = {
  /** "December": the month the steps run through, shown as "Start of December". */
  month: string;
  startCents: number;
  newClientsCents: number;
  addOnsCents: number;
  cancelledCents: number;
};

export type PlanShare = {
  id: string;
  /** The plan's monthly price, in cents. */
  planCents: number;
  clients: number;
  cents: number;
};

export type SourceId = "entrepreneurs" | "alone" | "friend" | "website";

export type SourceShare = { id: SourceId; clients: number; cents: number };

export type FailedStage = "retrying" | "being_called" | "paused" | "taken_down";
export const FAILED_STAGES: readonly FailedStage[] = [
  "retrying",
  "being_called",
  "paused",
  "taken_down",
];

export type YearRow = {
  year: number;
  /** "So far" for the year in progress. */
  inProgress: boolean;
  collectedCents: number;
  monthlyEndCents: number;
  clientsEnd: number;
  joined: number;
  left: number;
  /** A whole percent. */
  stayedPercent: number;
};

export type PaymentStatus = "paid" | "due" | "failed";
export type PaymentFilter = "all" | PaymentStatus;
export const PAYMENT_FILTERS: readonly PaymentFilter[] = [
  "all",
  "paid",
  "due",
  "failed",
];

export type PaymentMethod = "card" | "debit_order";

/** What a payment is for. */
export type PaymentFor =
  | { kind: "first_payment"; days: number; of: number }
  | { kind: "plan"; planCents: number; addOns: number };

export type PaymentRowVm = {
  id: string;
  /** "8 Dec". */
  date: string;
  client: string;
  for: PaymentFor;
  cents: number;
  method: PaymentMethod;
  status: PaymentStatus;
};

/** The keyset page on screen. A cursor is null when there is no page that way. */
export type PaymentsPage = {
  from: number;
  to: number;
  total: number;
  previousCursor: string | null;
  nextCursor: string | null;
};

export type RevenueVm = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** The cycle on screen: "26 Nov to 25 Dec". */
  period: string;
  monthlyMoney: {
    cents: number;
    /** More (or less) than the month before, in cents. */
    changeCents: number;
    /** The month compared with: "November". */
    comparedTo: string;
  };
  lastRun: {
    /** "25 November" and "25 Nov". */
    dateLabel: string;
    dateShort: string;
    cents: number;
    clients: number;
  };
  /** First payments made since the last run (part months). */
  sinceLastRun: { cents: number; newClients: number };
  failed: {
    cents: number;
    clients: number;
    stages: Record<FailedStage, { count: number; cents: number }>;
  };
  nextRun: { dateLabel: string; cents: number; clients: number };
  youKeepCents: number;
  chart: {
    range: RevenueRange;
    grain: RevenueGrain;
    bars: RevenueBar[];
  };
  waterfall: Waterfall;
  sources: {
    plans: PlanShare[];
    addOns: { clients: number; cents: number };
    channels: SourceShare[];
  };
  goingOut: {
    commissionCents: number;
    supportPayCents: number;
    friendCreditsCents: number;
  };
  years: YearRow[];
  payments: {
    filter: PaymentFilter;
    counts: Record<PaymentFilter, number>;
    /** What was typed in the search box. */
    search: string;
    /** The plan filter's name, or null for any plan. */
    plan: string | null;
    /** The method filter, or null for any method. */
    method: PaymentMethod | null;
    rows: PaymentRowVm[];
    page: PaymentsPage;
  };
};

/** The monthly money now: the start, plus new clients and add-ons, less what was cancelled. Whole cents, added as integers. */
export function waterfallNow(w: Waterfall): number {
  return w.startCents + w.newClientsCents + w.addOnsCents - w.cancelledCents;
}

/** What was collected this cycle: the last run and the first payments made since. */
export function collectedThisCycle(
  vm: Pick<RevenueVm, "lastRun" | "sinceLastRun">,
): number {
  return vm.lastRun.cents + vm.sinceLastRun.cents;
}

/** The share of the monthly money each source holds is read against this total (the plans and add-ons together). */
export function sourcesTotal(sources: RevenueVm["sources"]): number {
  return (
    sources.plans.reduce((sum, plan) => sum + plan.cents, 0) +
    sources.addOns.cents
  );
}

/** The most the chart bars hold: the tallest bar gets the full height. Never below 1, so an empty chart divides by something. */
export function chartMax(bars: readonly RevenueBar[]): number {
  return Math.max(1, ...bars.map((bar) => bar.cents));
}
