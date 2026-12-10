// admin/Credits: friend credits and refunds. Plain data. Money is whole cents. Dates are worded by the server in
// Africa/Johannesburg.

/** A client who earned a credit by telling a friend. What is left is the credit less what was used. */
export type CreditRowVm = {
  id: string;
  client: string;
  /** Two letters in the client's tile. */
  initials: string;
  /** The friend who joined. */
  friend: string;
  creditCents: number;
  usedCents: number;
};

export type RefundRowVm = {
  id: string;
  /** "2 Dec". */
  date: string;
  client: string;
  initials: string;
  cents: number;
  /** Why it was refunded. */
  why: string;
};

export type CreditsVm = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** The cycle on screen: "26 Nov to 25 Dec". */
  period: string;
  owedCents: number;
  clientsOwed: number;
  usedThisCycleCents: number;
  refundsThisCycle: { cents: number; payments: number };
  credits: CreditRowVm[];
  refunds: RefundRowVm[];
};

/** What a client may still use: the credit less what was used, whole cents, never below zero. */
export function creditLeft(
  row: Pick<CreditRowVm, "creditCents" | "usedCents">,
): number {
  return Math.max(0, row.creditCents - row.usedCents);
}
