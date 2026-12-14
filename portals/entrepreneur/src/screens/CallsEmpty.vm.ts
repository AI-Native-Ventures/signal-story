import {
  type CallsAccount,
  type CallsChrome,
  type CallsCountsResponse,
  CALLS_PATHS,
  callsChrome,
} from "./Calls.vm.ts";

/** The "To call" tab with nothing waiting (GET /api/ss/team/calls answered with an empty list). */
export type CallsEmptyVm = { chrome: CallsChrome; bringInHref: string };

export function callsEmptyVm(
  account: CallsAccount,
  counts: CallsCountsResponse,
): CallsEmptyVm {
  return {
    chrome: callsChrome(account, counts),
    bringInHref: CALLS_PATHS.bringIn,
  };
}
