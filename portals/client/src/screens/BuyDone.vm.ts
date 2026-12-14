/** The hand-over steps after "Paid": 2 the address moves, 3 the website moves, 4 the monthly payments stop. */
export type BuyDoneStep = 2 | 3 | 4;

/** The website is yours screen's view model. */
export type BuyDoneVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  /** What was paid, in cents (R5,000). */
  paidCents: number;
  /** The day the monthly payments stop, for example "25 December". */
  monthlyStopsLabel: string;
  /**
   * The hand-over step in progress. Steps before it show a tick, it shows the orange number, later ones an empty ring.
   * It is 2 right after paying.
   */
  step: BuyDoneStep;
};
