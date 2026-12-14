import type { CallsVm } from "./Calls.vm.ts";

/**
 * The first visit to "Your calls": the calls list with a four step tour over it. `tipsSeen` is what the server has on
 * her (GET /api/ss/team/me): once it holds "calls" the tour never shows again.
 */
export type FirstVisitTipsVm = {
  calls: CallsVm;
  tipsSeen: string[];
};

/** The tour's name in `tipsSeen`, and what is posted when she skips or finishes it (POST /api/ss/team/tips/seen). */
export const CALLS_TIP = "calls";

/** The tour has four steps. */
export const TIP_STEPS = 4;

/** Where the dark cover starts at each step, from the top of the phone: below the thing the step points at. */
export const TIP_COVER_TOPS = ["314px", "314px", "200px", "200px"] as const;

/** The tour shows while the server has not recorded it as seen. */
export const showCallsTour = (vm: FirstVisitTipsVm): boolean =>
  !vm.tipsSeen.includes(CALLS_TIP);
