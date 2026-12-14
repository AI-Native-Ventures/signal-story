/**
 * The My plan screen's view model. Every amount arrives ready-made from the server in whole cents (the screen never does
 * money math) and every date arrives already written for the owner, in Africa/Johannesburg.
 */
export type BillingVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  /** The plan as the owner knows it, for example "Website and 3 posts a week". */
  planName: string;
  /** What the owner pays each month, in cents. */
  monthlyCents: number;
  /** The next payment day, written out, for example "25 December". */
  nextPaymentLabel: string;
  /** The card the owner pays with: the last four digits. */
  card: { last4: string };
  /**
   * The upgrade offer: the monthly price of the next plan, in cents. Absent on the top plan (R1,500), where the upgrade
   * card is not drawn at all.
   */
  upgradeMonthlyCents?: number;
  /** The newest invoice, for the one line under "Invoices and receipts". Absent for a business with no invoice yet. */
  lastInvoice?: { dateLabel: string; amountCents: number; paid: boolean };
};
