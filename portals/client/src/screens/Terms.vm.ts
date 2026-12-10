/**
 * The Terms screen's view model: the terms in plain words, with this plan's own numbers, then the lawyer's text.
 * Prices and the pay day come from the plan settings, so a change there changes the screen, not the copy.
 */
export type TermsVm = {
  /** The business the terms are for, the grey name in the top bar. */
  businessName: string;
  /** Where the back arrow and "Back to payment" go (the payment screen the owner came from). */
  backHref: string;
  /** The monthly price as shown, for example "R500". */
  monthlyPrice: string;
  /** The day of the month the owner pays, as shown, for example "25th". */
  payDay: string;
  /** What it costs to buy the website instead of letting it come down, as shown, for example "R5,000". */
  buyOutPrice: string;
  /** The full terms and privacy notice, as the lawyer wrote it. Shown as given, never edited. */
  legalText: string;
};
