/**
 * The first page of the apply flow (board entrepreneur/Main): what an entrepreneur earns, in three lines, and the two
 * ways on. The numbers are the plan settings as shown (commission.step_bps, support.pay_cents), so a change there
 * changes the screen, not the copy.
 */
export type ApplyVm = {
  /** What one step won pays, a month, as shown, for example "10%". */
  stepPercent: string;
  /** The most the steps can pay, as shown, for example "30%". */
  maxPercent: string;
  /** What looking after a client pays, a month, as shown, for example "R200". */
  supportPay: string;
  /** Where "Apply" goes: the About you page. */
  applyHref: string;
  /** Where "I already work with Signal Story" goes: sign in. */
  signInHref: string;
};
