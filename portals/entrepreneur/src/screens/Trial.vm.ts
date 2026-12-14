import {
  type CallRowVm,
  type CallsChrome,
  type WaitingResponse,
  callRows,
} from "./Calls.vm.ts";

/**
 * The trial calls screen: her first five calls, which we check before she gets her full list
 * (GET /api/ss/team/calls/trial). It shows how far along she is and only the trial calls still waiting.
 */
export type TrialVm = {
  chrome: CallsChrome;
  /** Trial calls she has made. */
  made: number;
  /** Trial calls in all (5). */
  total: number;
  rows: CallRowVm[];
};

/** A waiting business as the trial answer sends it: `trial` says whether it is one of her five. */
export type TrialWaitingResponse = WaitingResponse & { trial: boolean };

export type TrialResponse = {
  made: number;
  total: number;
  waiting: TrialWaitingResponse[];
};

/** Only the businesses marked as trial calls are drawn, in the order the server sent them. */
export function trialVm(name: string, response: TrialResponse): TrialVm {
  return {
    // The trial has no tabs, so the counts are not drawn; the waiting count is the number of rows.
    chrome: {
      top: { kind: "name", name },
      counts: { toCall: 0, callBacks: 0, done: 0 },
    },
    made: response.made,
    total: response.total,
    rows: callRows(response.waiting.filter((item) => item.trial)),
  };
}
