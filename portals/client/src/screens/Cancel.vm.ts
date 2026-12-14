/** The three ways out of the plan screen. */
export type CancelChoice = "keep" | "buy" | "cancel";

/** The Before you go screen's view model. */
export type CancelVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  /** What it costs to buy the website, once off, in cents (R5,000). */
  buyPriceCents: number;
  /** The day the website comes down if the owner cancels, written out, for the confirm step. */
  endDateLabel: string;
  /** The choice picked at the start. "Keep my plan" is the board's. */
  choice: CancelChoice;
};
