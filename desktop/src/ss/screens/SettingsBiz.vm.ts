/**
 * The Settings, Business details screen's view model. A text field that is empty shows its placeholder ("[COMPANY NAME]")
 * until it is filled, so a half-set-up business is never mistaken for a finished one.
 */
export type SettingsBizVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** `business.trading_name`. */
  tradingName: string;
  /** `business.company`: the registered company. Empty until it is filled. */
  company: string;
  /** `business.number`: the registration number. Empty until it is filled. */
  registrationNumber: string;
  /** `business.address`. Empty until it is filled. */
  address: string;
  /** `business.email`: for billing questions. Empty until it is filled. */
  email: string;
  /** `business.vat`: registered for VAT. */
  vat: boolean;
  /** The number the next invoice gets: 143 is INV-000143. */
  nextInvoiceNumber: number;
  /** The number the next credit note gets: 4 is CN-000004. */
  nextCreditNoteNumber: number;
  /** The highest invoice number already issued. The next one must be above it. Live: never an edit. */
  highestInvoiceIssued: number;
  /** The highest credit note number already issued. */
  highestCreditNoteIssued: number;
};

/** What changed, by setting key. Each pair is one `PUT /api/ss/settings/{key}`. Numbers are the sequence numbers (143), not the text. */
export type SettingsBizPatch = Partial<{
  "business.trading_name": string;
  "business.company": string;
  "business.number": string;
  "business.address": string;
  "business.email": string;
  "business.vat": boolean;
  "business.next_invoice_number": number;
  "business.next_credit_note_number": number;
}>;
