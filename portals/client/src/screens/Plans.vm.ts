/** The two plans on offer. The server stores these two words. */
export type PlanId = "plan1" | "plan2";

/** What Continue hands over: the plan and whether we also do the posting. The server works out the money from these. */
export type PlanChoice = { plan: PlanId; posting: boolean };

/** One plan card. The words of each plan are in the screen's strings; the price is the server's setting. */
export type PlanOption = {
  id: PlanId;
  /** The monthly price as shown, for example "R500". */
  price: string;
};

/**
 * The Plans screen's view model: the two plans and the optional "we post for you" extra, before the owner pays. The screen
 * keeps what the owner picks until the view model changes under it; a new `plan` or `withPosting` here replaces it.
 * A view model with the same values as before keeps what the owner did; to start over the host mounts the screen again (a new React key).
 */
export type PlansVm = {
  /** The business the plans are for, the grey name in the top bar. */
  businessName: string;
  /** Where the back arrow goes (the preview the owner came from). */
  backHref: string;
  /** The plans, in the order drawn. Prices come from the plan settings, never from the screen. */
  plans: readonly PlanOption[];
  /** What the posting extra adds each month as shown, for example "R500". */
  postingPrice: string;
  /** The plan that is picked when the screen opens. */
  plan: PlanId;
  /** Whether the posting extra is on when the screen opens. */
  withPosting: boolean;
  /** True while the quote is being made: Continue shows its busy look and cannot be pressed again. */
  continuing: boolean;
};
