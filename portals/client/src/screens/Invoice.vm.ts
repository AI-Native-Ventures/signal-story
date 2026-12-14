/** One line of what was paid for. */
export type InvoiceLine = {
  /** Stable for the invoice. Keys the line. */
  id: string;
  /** What it was for, for example "Website and 3 posts a week". */
  description: string;
  /** The line's amount with cents, for example "R500.00". */
  amount: string;
  /** The days it covers. Drawn as a second line under the description. */
  period: {
    /** For example "26 November". */
    from: string;
    /** For example "25 December". */
    to: string;
  };
};

/** The One invoice screen's view model: a paid invoice and receipt. Every figure is shown as the server wrote it. */
export type InvoiceVm = {
  /** The business the invoice is for, the grey name in the top bar. */
  businessName: string;
  /** Where the back arrow goes (the invoice list). */
  backHref: string;
  /** The invoice number (six digits, ruling R2), for example "INV-000003". */
  number: string;
  /** Who the invoice is from, for example "Signal Story". */
  from: string;
  /** The company's registration number as printed on the invoice. */
  companyNumber: string;
  /** Who it is to (the business). */
  to: string;
  /** For example "25 November 2026". */
  date: string;
  lines: InvoiceLine[];
  /** With cents, for example "R500.00". */
  total: string;
  /** The day the payment went through, for example "25 November 2026". */
  paidOn: string;
  /** How it was paid, for example "Card ending 4821". */
  paidWith: string;
  /** The signed link to the invoice as a PDF. "Save as PDF" is a link to exactly this. */
  pdfUrl: string;
};
