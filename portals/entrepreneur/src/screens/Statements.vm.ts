import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Statements (entrepreneur/Statements), from GET /api/ss/team/earnings/statements. The response holds no account
 * number, only the bank's name and the last 4 characters of the account a month was paid to: that is all a
 * statement row may show. Money is whole cents, dates are plain Johannesburg days.
 */
export type StatementRowVm =
  | {
      id: string;
      month: string;
      amountCents: number;
      /** This month, not paid yet: the caption names the pay day. */
      state: "soFar";
      payDate: string;
    }
  | {
      id: string;
      month: string;
      amountCents: number;
      state: "paid";
      bankName: string;
      /** The last 4 characters of the account it was paid to. Never the full number. */
      accountLast4: string;
    };

export type StatementsVm = {
  frame: TeamFrameVm;
  /** Everything earned since the first month listed, in whole cents. */
  totalCents: number;
  /** A plain day in that first month ("2026-10-01"); the screen shows the month name. */
  sinceMonth: string;
  rows: StatementRowVm[];
};
