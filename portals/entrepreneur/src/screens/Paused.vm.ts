import {
  type CallsAccount,
  type CallsChrome,
  callsChrome,
} from "./Calls.vm.ts";

/**
 * The paused calls screen (GET /api/ss/team/calls answered `paused`): she made no calls for a while, so her list went to
 * someone else. "I am back" posts POST /api/ss/team/back.
 */
export type PausedVm = {
  chrome: CallsChrome;
  /** How many days without a call paused her. */
  inactiveDays: number;
  /** "I am back" is on its way to the server: the button shows the ring and ignores taps. */
  submitting?: boolean;
};

export type PausedResponse = { inactiveDays: number };

export function pausedVm(
  account: CallsAccount,
  response: PausedResponse,
): PausedVm {
  // Nothing waits for her while she is paused, so the tab counts are zero and the screen shows no tabs.
  return {
    chrome: callsChrome(account, { to_call: 0, call_backs: 0, done: 0 }),
    inactiveDays: response.inactiveDays,
  };
}
