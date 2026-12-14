import { t } from "@signal-story/i18n";
import {
  type CallsAccount,
  type CallsChrome,
  type CallsCountsResponse,
  CALLS_PATHS,
  callsChrome,
  johannesburg,
  weekdayName,
} from "./Calls.vm.ts";

/** One business that asked to be called back, as the server sends it. `at` is when, in epoch milliseconds. */
export type CallBackResponse = {
  id: string;
  business: string;
  place: string;
  at: number;
  note: string;
};

export type CallBackRowVm = {
  id: string;
  name: string;
  place: string;
  /** "Today, 14:00" or "Thursday, 09:00", in Johannesburg time. */
  when: string;
  note: string;
  /** The next one due: drawn as the open card. */
  next: boolean;
  href: string;
};

export type CallBacksVm = { chrome: CallsChrome; rows: CallBackRowVm[] };

export type CallBacksResponse = {
  counts: CallsCountsResponse;
  callBacks: CallBackResponse[];
};

/** "Today, 14:00" for a time on `now`'s day in Johannesburg, else the weekday and the clock: "Thursday, 09:00". */
export function callBackWhen(at: number, now: number): string {
  const time = johannesburg(at);
  if (time.day === johannesburg(now).day)
    return t("entrepreneur.call-backs.today", { clock: time.clock });
  return t("entrepreneur.call-backs.later", {
    weekday: weekdayName(time.weekday),
    clock: time.clock,
  });
}

/** Rows keep the server's order (soonest first); the first is the next one due. */
export function callBacksVm(
  account: CallsAccount,
  response: CallBacksResponse,
  now: number,
): CallBacksVm {
  return {
    chrome: callsChrome(account, response.counts),
    rows: response.callBacks.map((item, index) => ({
      id: item.id,
      name: item.business,
      place: item.place,
      when: callBackWhen(item.at, now),
      note: item.note,
      next: index === 0,
      href: CALLS_PATHS.brief(item.id),
    })),
  };
}
