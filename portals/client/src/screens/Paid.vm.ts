/**
 * Where the payment stands as the server knows it. "waiting": the owner is back from PayFast but the server has not yet
 * processed PayFast's own message (the ITN), so nothing is claimed yet. "paid": the server has the money.
 */
export type PaidState = "waiting" | "paid";

/**
 * The Paid screen's view model: what the owner sees on coming back from PayFast. There is no tab bar and no back arrow, the
 * owner has just paid. The screen draws what the view model says and keeps nothing of its own.
 */
export type PaidVm = {
  /** The business the plan is for, the grey name in the top bar. */
  businessName: string;
  /** "waiting" shows the loading state on the first step and no "We got your ..." line. */
  state: PaidState;
  /** What was paid as shown, for example "R300". Only drawn when the state is "paid". */
  amount: string;
  /** Where Set up my website address goes (the Domain screen). */
  domainHref: string;
  /** Where Do this later goes (the owner's home). */
  laterHref: string;
};
