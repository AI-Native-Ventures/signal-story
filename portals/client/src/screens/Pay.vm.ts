/** The ways to pay. Only the ones the settings turn on are in the view model. */
export type PayMethod = "card" | "debit_order";

/** One field of the hosted PayFast form. */
export type PayFormField = { name: string; value: string };

/**
 * The hosted PayFast form, as the server built it for this checkout (signed, with our reference). The screen posts it as
 * it is, in this order, with a real form POST: nothing is fetched and nothing is added or changed.
 */
export type PayForm = {
  /** PayFast's address (the sandbox one on canary). */
  action: string;
  /** One hidden input each, in this order. */
  fields: readonly PayFormField[];
};

/** What the owner has picked and ticked. The way to pay is null until one is picked. */
export type PayPicks = {
  method: PayMethod | null;
  termsAccepted: boolean;
  /** The WhatsApp notices tick. */
  whatsapp: boolean;
};

/** What Pay hands over: the picks, with a way to pay (Pay waits for one). */
export type PayChoice = PayPicks & { method: PayMethod };

/**
 * The Pay screen's view model: the quote the owner is about to pay and the checkout that goes with it. Every amount is the
 * server's own, already worked out and shown as text; the screen adds nothing up. The screen keeps what the owner picks and
 * ticks until the view model changes under it; a new `method`, `termsAccepted` or `whatsapp` here replaces it.
 * A view model with the same values as before keeps what the owner did; to start over the host mounts the screen again (a new React key).
 */
export type PayVm = {
  /** The business the plan is for, the grey name in the top bar. */
  businessName: string;
  /** Where the back arrow goes (the Plans screen). */
  backHref: string;
  /** Where the terms and privacy notice link goes (the Terms screen). */
  termsHref: string;
  /** The plan as named on the quote, for example "Website and 3 posts a week". */
  planName: string;
  /** The days today's amount covers as shown, for example "8 to 25 December". */
  todayPeriod: string;
  /** Today's amount, for example "R300". The Pay button shows the same amount. */
  todayAmount: string;
  /** The day of the month the next payments are taken, for example "25th". */
  thenDay: string;
  /** The amount from then on, each month, for example "R500". */
  thenAmount: string;
  /** The owner's number as shown, for example "082 555 0142". */
  phone: string;
  /** The ways to pay that are on, in the order drawn. A way that is off is not here and is not drawn. */
  methods: readonly PayMethod[];
  /** The way that is picked when the screen opens. */
  method: PayMethod | null;
  /** The terms tick when the screen opens. The board draws it on; the server still needs the owner's yes. */
  termsAccepted: boolean;
  /** The WhatsApp notices tick when the screen opens. The board draws it on. */
  whatsapp: boolean;
  /** The hosted form Pay posts. */
  form: PayForm;
  /** True while the checkout is being made or the owner is on their way to PayFast: Pay shows its busy look. */
  paying: boolean;
};
