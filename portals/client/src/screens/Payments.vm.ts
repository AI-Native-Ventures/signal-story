/** One payment in the list: an invoice and receipt, always for a payment that went through. */
export type PaymentRow = {
  /** Stable for the life of the list. Keys the row. */
  id: string;
  /** The invoice date as shown, for example "25 November 2026". */
  date: string;
  /** The amount paid as shown, for example "R500". */
  amount: string;
  /** Where the row goes: the invoice. */
  href: string;
};

/** The Invoices and receipts screen's view model. */
export type PaymentsVm = {
  /** The business the invoices are for, the grey name in the top bar. */
  businessName: string;
  /** Where the back arrow goes (the My plan screen). */
  backHref: string;
  /** The next payment, as shown. Left out when nothing more is due (the plan has ended), and the block is not drawn. */
  nextPayment?: {
    /** For example "25 December". */
    date: string;
    /** For example "R500". */
    amount: string;
  };
  /** Newest first, in the order to draw. */
  rows: PaymentRow[];
  /** The cursor for the next page of rows. Set only when there are more; "Load more" is drawn only then. */
  next?: string;
  /** A page is on its way: "Load more" shows its ring and ignores taps. */
  loadingMore?: boolean;
};
