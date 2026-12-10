// admin/Main (the Home screen): everything the admin's first page draws. Plain data, the same shape `GET /api/ss/home` answers
// (crates/buzz-relay/src/ss/home.rs). Money is whole cents. Times and dates are worded by the server in Africa/Johannesburg.
// A field that is `null` is not drawn: money is `null` for a role that may not see money, `sending` until sending exists.

/** The time of day the greeting is for, in Johannesburg. */
export type HomePeriod = "morning" | "afternoon" | "evening";

export type HomeClients = {
  paying: number;
  /** "Goal: 500". */
  goal: number;
  joinedThisMonth: number;
  leftThisMonth: number;
  /** Paying clients at the start of the month: the base of "1 of 34 left this month". */
  monthStart: number;
};

export type HomeMoney = {
  monthlyCents: number;
  plansCents: number;
  addOnsCents: number;
  /** Owed to entrepreneurs this month. */
  owedCents: number;
};

export type HomePipeline = {
  /** Owners who said Build it and are not paying yet. */
  count: number;
  /** What they would bring a month if all joined at `assumedPlanCents`. `null` without the money role. */
  worthCents: number | null;
  /** What the usual share of them would bring. `null` without the money role. */
  expectedCents: number | null;
  assumedPlanCents: number;
  /** The share that usually join, in percent: 30 reads "3 in 10". */
  usualClosePercent: number;
};

export type HomeRevenuePoint = { day: number; cents: number };

/** New monthly revenue added so far this month, one point per day that has passed (today last). */
export type HomeRevenueChart = {
  /** "December". */
  month: string;
  /** How many days the month has. */
  days: number;
  points: HomeRevenuePoint[];
};

export type HomeNeedRow = {
  id: string;
  /** "Chat handed over". */
  kindLabel: string;
  tone: "info" | "attention";
  name: string;
  summary: string;
  owner: { name: string; entrepreneur: boolean };
  /** "2 hours". */
  age: string;
};

export type HomeFunnel = {
  found: number;
  offersSent: number;
  saidBuildIt: number;
  previewReady: number;
  previewsBuilding: number;
  opened: number;
  paid: number;
  /** Previews that sat unopened for `ignoredHours` and went to entrepreneurs. */
  handedToEntrepreneurs: number;
  ignoredHours: number;
};

export type HomeSendingNumber = {
  name: string;
  owner: string;
  sentToday: number;
  cap: number;
  state: "sending" | "cap_reached" | "starts_at";
  /** "08:00", for `starts_at`. */
  startsAt: string | null;
};

export type HomeSending = {
  state: "healthy" | "needs_attention";
  sentToday: number;
  cap: number;
  quality: "green" | "yellow" | "red";
  repliesToday: number;
  blocked7d: number;
  optedOut7d: number;
  numbers: HomeSendingNumber[];
};

export type HomeAgentState = "running" | "done_for_today" | "needs_a_person";

export type HomeAgentLine = {
  line: string;
  value: number;
  /** "found", "offers sent". */
  unit: string;
  /** The value is money in cents. */
  cents: boolean;
  state: HomeAgentState;
};

/** The six agents the board draws, in board order. An agent with no line is not drawn. */
export const HOME_AGENTS = [
  "scout",
  "messenger",
  "designer",
  "publisher",
  "success",
  "bookkeeper",
] as const;
export type HomeAgentSlug = (typeof HOME_AGENTS)[number];
export type HomeAgentLines = Record<HomeAgentSlug, HomeAgentLine | null>;

export type HomeEntrepreneurRow = {
  id: string;
  name: string;
  area: string;
  callsWaiting: number;
  closedThisMonth: number;
  clients: number;
  /** `null` without the money role. */
  owedCents: number | null;
};

export type HomeEntrepreneurs = {
  active: number;
  callsWaiting: number;
  closedThisMonth: number;
  /** `null` without the money role. */
  owedCents: number | null;
  rows: HomeEntrepreneurRow[];
};

export type HomeComingUp = {
  id: string;
  /** "25 Dec", "Tomorrow", "Monday". */
  when: string;
  title: string;
  detail: string;
};

export type HomeNewestClient = {
  id: string;
  /** "Today", "Sat". */
  when: string;
  name: string;
  /** "R500 plan. Came from an offer". */
  detail: string;
};

export type HomeAddOns = {
  monthlyCents: number;
  clientsWithAddOn: number;
  /** The most taken add-on, or `null` when none is taken. */
  mostPopular: string | null;
};

export type HomeVm = {
  firstName: string;
  period: HomePeriod;
  /** "Monday 7 December". */
  dateLabel: string;
  /** The red count on "Needs a person". */
  needsCount: number;
  clients: HomeClients;
  money: HomeMoney | null;
  pipeline: HomePipeline;
  revenueChart: HomeRevenueChart | null;
  needs: HomeNeedRow[];
  funnel: HomeFunnel;
  sending: HomeSending | null;
  agentLines: HomeAgentLines;
  entrepreneurs: HomeEntrepreneurs;
  comingUp: HomeComingUp[];
  newestClients: HomeNewestClient[];
  addOns: HomeAddOns | null;
};

/** A whole percent of `part` in `whole`, rounded to the nearest, or `null` when there is no whole to take it of. */
export function percentOf(part: number, whole: number): number | null {
  if (whole <= 0) return null;
  return Math.round((part / whole) * 100);
}

/** The width of a bar, 0 to 100, as a share of `whole` (not rounded, so a bar is as long as the number says). */
export function barPercent(part: number, whole: number): number {
  if (whole <= 0) return 0;
  return Math.min(100, Math.max(0, (part / whole) * 100));
}

/** Clients still with us out of those at the start of the month, in percent. `null` when nobody was a client then. */
export function stayedPercent(clients: HomeClients): number | null {
  const left = percentOf(clients.leftThisMonth, clients.monthStart);
  return left === null ? null : 100 - left;
}

/** Clients still to find for the goal; never below zero. */
export function toGo(clients: HomeClients): number {
  return Math.max(0, clients.goal - clients.paying);
}

/**
 * The scale of the revenue line: four gridlines above zero, the step the smallest of 1, 2 or 5 times a power of ten (in rand)
 * that fits the biggest point in four steps. R5,500 gives R2,000 steps and a top of R8,000; nothing yet gives R500 steps.
 */
export function chartScale(maxCents: number): {
  stepCents: number;
  topCents: number;
} {
  const minimum = 50_000;
  const wanted = Math.max(minimum, Math.ceil(maxCents / 4));
  const power = 10 ** Math.floor(Math.log10(wanted));
  const step =
    [1, 2, 5, 10]
      .map((m) => m * power)
      .find((candidate) => candidate >= wanted) ?? wanted;
  return { stepCents: step, topCents: step * 4 };
}

/** The days labelled under the revenue line: the 1st, then every 5th, and the last day of the month. */
export function chartDayTicks(days: number): number[] {
  const ticks = [1];
  for (let day = 5; day < days - 2; day += 5) ticks.push(day);
  if (days > 1) ticks.push(days);
  return ticks;
}

/** The usual close rate as the board words it: 30 percent is "3 in 10". */
export function usualOutOfTen(percent: number): number {
  return Math.round(percent / 10);
}
