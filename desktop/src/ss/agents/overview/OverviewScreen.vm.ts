import type { AgentName } from "@signal-story/ui";

/** The words on an agent's status: the Agents board draws these three and no others. */
export type AgentChip = "running" | "done" | "needs_person";

/** The two tabs of the Today feed. */
export type FeedTab = "everything" | "problems";

/** One agent in the table under the tiles. Numbers are whole; money is in cents. */
export type AgentRowVm = {
  slug: AgentName;
  /** A proper name ("Scout"), so it comes from the data. */
  name: string;
  /** "Research. Finds businesses worth contacting". */
  role: string;
  chip: AgentChip;
  /** What it is doing right now, in words ("Searching upholstery in Tembisa"). */
  doingNow: string;
  doneToday: number;
  withoutPersonPercent: number;
  handedOver: number;
  costCents: number;
  /** The On switch. */
  on: boolean;
};

/** One agent's card in the strip above the tiles: its main count today, or an amount of money in cents. */
export type StripCardVm = { slug: AgentName } & (
  | { count: number }
  | { cents: number }
);

/** How the badge on a feed row is coloured. The text carries the meaning. */
export type FeedTone = "danger" | "neutral" | "success";

export type FeedRow = {
  id: string;
  /** "09:52", Africa/Johannesburg. */
  time: string;
  /** The agent's name ("Support"). */
  agent: string;
  /** The badge: "Handed over". */
  what: string;
  tone: FeedTone;
  text: string;
};

/** Which fixed limit a row of the Limits card is. */
export type LimitKey =
  | "businessesPerDay"
  | "offersPerDayPerNumber"
  | "previewsAtOnce"
  | "spendPerDay";

export type LimitRow = { key: LimitKey } & (
  | { count: number }
  | { cents: number }
);

export type OverviewVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  tiles: {
    jobsDone: number;
    withoutPersonPercent: number;
    handedOver: number;
    /** How many of the handed-over jobs are still open. */
    stillOpen: number;
    costCents: number;
    costPerClientCents: number;
  };
  strip: StripCardVm[];
  agents: AgentRowVm[];
  feed: {
    tab: FeedTab;
    counts: { everything: number; problems: number };
    /** "1 to 6 of 265": the rows on screen out of all that match the tab. */
    range: { from: number; to: number; total: number };
    rows: FeedRow[];
  };
  limits: LimitRow[];
};

/** 8800 cents -> "R88". Whole rand, a comma for thousands. */
export function rands(cents: number): string {
  const whole = String(Math.round(cents / 100));
  return `R${whole.replace(/\B(?=(\d{3})+(?!\d))/g, ",")}`;
}
