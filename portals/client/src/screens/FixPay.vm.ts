/** How the owner can fix a payment that did not go through. */
export type FixPayMethod = "card_again" | "new_card" | "debit_order";

/**
 * The Fix my payment screen's view model. Amounts are whole cents, dates arrive written out (Africa/Johannesburg). The
 * two warning days come from the settings, so a change there changes the sentence, not the copy.
 */
export type FixPayVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  /** The plan as the owner knows it. */
  planName: string;
  /** What is due now, in cents. */
  amountCents: number;
  /** The day the payment was due, for example "25 November". */
  wasDueLabel: string;
  /** The card on file: the last four digits. */
  card: { last4: string };
  /** Days after the due date when the website pauses (setting: 14 by default). */
  pauseDay: number;
  /** Days after the due date when the website comes down (setting: 30 by default). */
  takedownDay: number;
  /** The way picked at the start. Card again is the board's. */
  method: FixPayMethod;
  /** The payment is being made: the button shows its ring and ignores a second tap. */
  submitting?: boolean;
  /** The last try was declined: a line under the button says so (gap G8). */
  declined?: boolean;
};
