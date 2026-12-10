// admin/Leaving: clients who are going, and what happens to each. Plain data. Money is whole cents. Dates are worded by the
// server in Africa/Johannesburg.

export type LeavingTab = "cancelling" | "buying" | "paused" | "gone";
export const LEAVING_TABS: readonly LeavingTab[] = [
  "cancelling",
  "buying",
  "paused",
  "gone",
];

/** What happens to the client's website: it comes down, or they are buying it and it is handed over. */
export type LeavingOutcome =
  | { kind: "website_down" }
  | { kind: "buying"; priceCents: number };

/** The one button on a row. The server's rules sit behind it; here it only asks. */
export type LeavingAction = "win_back" | "open" | "hand_over";

export type LeavingRowVm = {
  id: string;
  client: string;
  /** Two letters in the client's tile. */
  initials: string;
  /** What the client said. */
  why: string;
  /** What they pay each month, in cents. */
  paysCents: number;
  /** "25 Dec". */
  lastDay: string;
  outcome: LeavingOutcome;
  /** The entrepreneur who closed them, or null when nobody did. */
  entrepreneur: string | null;
  action: LeavingAction;
};

/** The four steps of handing over a bought website, in the order they happen. */
export type HandOverStepId = "paid" | "address" | "files" | "payments";
export const HAND_OVER_STEPS: readonly HandOverStepId[] = [
  "paid",
  "address",
  "files",
  "payments",
];

export type HandOverStepVm = {
  id: HandOverStepId;
  /** done: finished. waiting: not yet, and `waitingFor` says on whom when it is known. */
  state: "done" | "waiting";
  /** The agent the step waits for: "Designer". */
  waitingFor?: string;
};

export type LeavingVm = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** The cycle on screen: "26 Nov to 25 Dec". */
  period: string;
  cancelling: { count: number; monthlyCents: number };
  buying: { count: number; onceCents: number };
  paused: number;
  wonBackThisMonth: number;
  tab: LeavingTab;
  tabCounts: Record<LeavingTab, number>;
  rows: LeavingRowVm[];
  /** The bought website being handed over, with its four steps. Null when none is. */
  handOver: { priceCents: number; steps: HandOverStepVm[] } | null;
};
