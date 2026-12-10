/**
 * Where the month's run is:
 * - not_ready: before the pay date, nothing can be approved yet.
 * - ready: the pay date has come and the run waits for an admin's approval.
 * - approved: approved and frozen; it waits to be marked as paid (the one state no board draws, canary only).
 * - paid: marked as paid.
 */
export type PayoutRunState = "not_ready" | "ready" | "approved" | "paid";

/** What one person's line says about money reaching them. `bank_missing` lines are outside the run's total. */
export type PayoutLineState = "ready" | "bank_missing" | "approved" | "paid";

/** One person's line of a run. Money is whole cents, worked out by the server: nothing here is added up on screen. */
export type PayoutLineVm = {
  id: string;
  name: string;
  initials: string;
  commissionCents: number;
  supportCents: number;
  /** The server's total for this person: commission plus support pay. */
  totalCents: number;
  /** Where it is paid. The last four characters of the account only; null while the person has no bank details. */
  bank: { name: string; last4: string } | null;
  state: PayoutLineState;
};

/** An earlier run, in the list under the table. */
export type PayoutEarlierRunVm = {
  id: string;
  /** "November". */
  monthLabel: string;
  people: number;
  totalCents: number;
  /** "30 Nov". */
  paidOn: string;
};

/** The Payouts screen's view model. */
export type PayoutsVm = {
  needsCount?: number;
  /** What this person may do. Without `approve` (Run the day, See money only) there is no approve or mark-as-paid button. */
  can: { approve: boolean };
  run: {
    id: string;
    /** "December": the word the approve button takes. */
    monthLabel: string;
    /** "31 December": the pay date, as the card heading and the "Opens on" hint. */
    payDate: string;
    state: PayoutRunState;
    /** The whole run as the server counted it. Never the sum of the lines shown (a person without bank details is outside it). */
    totalCents: number;
    commissionCents: number;
    supportCents: number;
    /** People whose bank details are missing. */
    missingBankCount: number;
  };
  lines: PayoutLineVm[];
  earlier: PayoutEarlierRunVm[];
};
