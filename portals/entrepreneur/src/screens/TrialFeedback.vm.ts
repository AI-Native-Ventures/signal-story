/** What the call ended in, the five results of the call result page. */
export type TrialResult =
  | "will_pay"
  | "wants_change"
  | "call_back"
  | "no_answer"
  | "not_interested";

/** The four things the server checks about one trial call. */
export type TrialChecks = {
  /** The call was recorded within 10 minutes of the call. */
  recordedWithin10Min: boolean;
  /** The owner opened the link after the call. */
  openedAfterCall: boolean;
  /** The owner's one tap: was the call helpful. Null: she was not asked (yet), so there is no row. */
  ownerSaidHelpful: boolean | null;
  /** The owner has paid. */
  paid: boolean;
};

/**
 * entrepreneur/TrialFeedback (`/trial/{n}`): how trial call n went, as four ticks and a note from Signal Story. The
 * coach note is the Support agent's draft that a person approved; there is none until it exists, and then no box.
 */
export type TrialFeedbackVm = {
  /** Where the back arrow goes (the trial page). */
  backHref: string;
  /** The entrepreneur's own short name, the grey text in the top bar, for example "Nandi P.". */
  name: string;
  /** Which trial call this is (2) of how many (5). */
  n: number;
  of: number;
  /** The business that was called. */
  business: string;
  /** What the call ended in. */
  result: TrialResult;
  checks: TrialChecks;
  /** What Signal Story says about the call. Null: the box is not drawn. */
  note: string | null;
  /** Where "Go to call 3" goes: the next trial call, or the trial page after the last one. */
  nextHref: string;
};

/** One row of ticks. `done` is a green tick, else the orange warning. */
export type TrialRow = {
  id: "recorded" | "opened" | "helpful" | "paid";
  done: boolean;
};

/** The rows to draw, in the board's order. The helpful row is left out when the owner was not asked. */
export function trialRows(checks: TrialChecks): TrialRow[] {
  const rows: TrialRow[] = [
    { id: "recorded", done: checks.recordedWithin10Min },
    { id: "opened", done: checks.openedAfterCall },
  ];
  if (checks.ownerSaidHelpful !== null)
    rows.push({ id: "helpful", done: checks.ownerSaidHelpful });
  rows.push({ id: "paid", done: checks.paid });
  return rows;
}
