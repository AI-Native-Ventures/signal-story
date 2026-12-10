// The view model of the Applications page (admin/Applications): four figures, a chip for each group of applicants, the
// applicants of the chosen group, and the people who are joining. Plain data. Nothing here is money. Days the server words
// ("Today", "2 days ago") arrive as text; a day it can give as a date arrives as an ISO date.

/** The chips, in the order the board draws them. */
export type ApplicationsFilter = "new" | "joining" | "waiting" | "declined";
export const APPLICATIONS_FILTERS: readonly ApplicationsFilter[] = [
  "new",
  "joining",
  "waiting",
  "declined",
];

/** Where an application came from: the apply page, an invite the admin sent, or an entrepreneur who brought the person. */
export type ApplicationSource =
  | { kind: "apply" }
  | { kind: "invite" }
  | { kind: "person"; name: string };

/** How the voice note was rated. Null is not scored yet. */
export type Rating = "strong" | "fair" | "weak";

export type ApplicantRow = {
  id: string;
  /** "Nandi P." */
  name: string;
  /** "Alexandra" */
  area: string;
  source: ApplicationSource;
  /** "Zulu, English" */
  speaks: string;
  hoursAWeek: number;
  rating: Rating | null;
  /** "Today", "Yesterday", "2 days ago". Worded by the server. */
  applied: string;
};

/** One step of joining. `sent` is an agreement that went out and is not signed yet. */
export type JoiningStep =
  | { kind: "done" }
  | { kind: "sent"; on: string }
  | { kind: "progress"; done: number; of: number }
  | { kind: "notYet" };

export type JoiningRow = {
  id: string;
  name: string;
  area: string;
  agreement: JoiningStep;
  training: JoiningStep;
  practiceCall: JoiningStep;
  trialCalls: JoiningStep;
  payoutDetails: JoiningStep;
};

export type ApplicationsVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  tiles: {
    /** New applications, and "Oldest: 2 days" under it. */
    new: number;
    /** "2 days". Worded by the server. */
    oldestNew: string;
    joining: number;
    /** Joining people who are on trial calls. */
    onTrialCalls: number;
    active: number;
    /** The most active entrepreneurs there can be. The room is this less `active`. */
    maxActive: number;
    waitingList: number;
  };
  /** The chip on screen. */
  filter: ApplicationsFilter;
  /** The number on each chip. */
  counts: Record<ApplicationsFilter, number>;
  /** The applicants of the chosen group. The caller sends the next model when a chip is chosen. */
  applicants: ApplicantRow[];
  joining: JoiningRow[];
};

/** "Review calls" once a person has started trial calls, "Nudge" before. */
export function joiningAction(row: JoiningRow): "review" | "nudge" {
  const trial = row.trialCalls;
  return trial.kind === "done" || (trial.kind === "progress" && trial.done > 0)
    ? "review"
    : "nudge";
}

/** How many more entrepreneurs there is room for. Never below nothing. */
export function roomFor(tiles: ApplicationsVm["tiles"]): number {
  return Math.max(0, tiles.maxActive - tiles.active);
}
