export type PaymentStatus = "paid" | "partRefunded" | "refunded";

/** How the client paid. `last4` is the end of the card number or the bank account. */
export type PaymentMethod = { kind: "card" | "debitOrder"; last4: string };

/** What the payment was for, in words the server has already worked out (dates are Africa/Johannesburg). */
export type PaymentPurpose = {
  /** "First payment, 8 to 25 December". */
  text: string;
  /** What the plan costs each month, in cents. */
  planCents: number;
  /** "Worked out as 18 of 30 days". */
  days: { charged: number; of: number };
};

/** Where the money went. Cents; `feeText` is the setting's words (a placeholder until the fee is known). */
export type PaymentSplit = {
  /** What Signal Story keeps. */
  keepsCents: number;
  /** The entrepreneur's share. Null while there is none to show (commission lands in Phase 5): the line is not drawn. */
  commission: { name: string; percent: number; cents: number } | null;
  feeText: string;
};

/** One line of the payment's history. `dateText` is as the board writes it ("8 Dec"). */
export type PaymentHistoryLine = { id: string; dateText: string; text: string };

/** The Revenue, one payment screen's view model. */
export type PaymentVm = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  paymentId: string;
  /** The client's business name, as it is written. */
  business: string;
  amountCents: number;
  status: PaymentStatus;
  purpose: PaymentPurpose;
  method: PaymentMethod;
  /** PayFast's own payment number (provider_ref), not the SS reference. */
  payfastReference: string;
  invoiceNumber: string;
  split: PaymentSplit;
  history: PaymentHistoryLine[];
  /** What is left to refund, in cents. The Amount field starts here. */
  unrefundedCents: number;
};

/** What Refund sends: one key for as long as the form is open, so a retry or a double click cannot refund twice. */
export type RefundRequest = {
  cents: number;
  why: string;
  alsoStopPlan: boolean;
  takeBackCommission: boolean;
  idempotencyKey: string;
};
