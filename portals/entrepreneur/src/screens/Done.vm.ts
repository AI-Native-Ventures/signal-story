import { t } from "@signal-story/i18n";
import {
  type CallsAccount,
  type CallsChrome,
  type CallsCountsResponse,
  callsChrome,
  johannesburg,
  weekdayName,
} from "./Calls.vm.ts";

/** How a call ended. */
export const DONE_OUTCOMES = [
  "paid",
  "waiting_to_pay",
  "wants_change",
  "no_answer",
  "not_interested",
] as const;
export type DoneOutcome = (typeof DONE_OUTCOMES)[number];

/** One finished business as the server sends it. `at` is the day it ended (epoch ms); `detail` is the server's one line. */
export type DoneResponse = {
  id: string;
  business: string;
  at: number;
  detail: string;
  outcome: string;
};

export type DoneRowVm = {
  id: string;
  name: string;
  /** "Today. Paid 10 minutes ago." */
  line: string;
  outcome: DoneOutcome;
};

export type DoneVm = { chrome: CallsChrome; rows: DoneRowVm[] };

export type DoneListResponse = {
  counts: CallsCountsResponse;
  done: DoneResponse[];
};

const isOutcome = (value: string): value is DoneOutcome =>
  (DONE_OUTCOMES as readonly string[]).includes(value);

/** "Today", "Yesterday", the weekday for the last six days ("Monday"), and "Earlier" beyond that. Johannesburg days. */
export function dayLabel(at: number, now: number): string {
  const then = johannesburg(at);
  const age = johannesburg(now).day - then.day;
  if (age <= 0) return t("entrepreneur.done.today");
  if (age === 1) return t("entrepreneur.done.yesterday");
  if (age < 7) return weekdayName(then.weekday);
  return t("entrepreneur.done.earlier");
}

/** Rows keep the server's order. A row with an outcome we do not know is dropped. */
export function doneVm(
  account: CallsAccount,
  response: DoneListResponse,
  now: number,
): DoneVm {
  const rows: DoneRowVm[] = [];
  for (const item of response.done) {
    if (!isOutcome(item.outcome)) continue;
    rows.push({
      id: item.id,
      name: item.business,
      line: t("entrepreneur.done.line", {
        day: dayLabel(item.at, now),
        detail: item.detail,
      }),
      outcome: item.outcome,
    });
  }
  return { chrome: callsChrome(account, response.counts), rows };
}
