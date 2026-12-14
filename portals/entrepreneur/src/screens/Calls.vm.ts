import { t } from "@signal-story/i18n";

/**
 * The calls screens' shared view models and the builders that make them from the server's answers
 * (GET /api/ss/team/calls, .../calls/backs, .../calls/done, .../calls/trial). The server's answers are assumed here
 * until the server contract is final: the shapes below are what the builders read, nothing more.
 */

/** Where the links on these screens go. The router (P5-T44) owns the real routes; these are the paths the boards link to. */
export const CALLS_PATHS = {
  toCall: "/calls",
  callBacks: "/calls/backs",
  done: "/calls/done",
  help: "/help",
  alerts: "/alerts",
  account: "/me",
  clients: "/clients",
  earnings: "/earnings",
  guide: "/guide",
  bringIn: "/my-link",
  brief: (id: string) => `/calls/${id}`,
} as const;

/** The three tab counts. They come from the server, never from the length of the list on screen. */
export type CallsCounts = { toCall: number; callBacks: number; done: number };

/** The top bar: the help, alerts and account cluster, or just the person's name (the trial screen). */
export type CallsTop =
  | { kind: "actions"; initials: string; unread: number }
  | { kind: "name"; name: string };

/** What every calls screen draws around its list: the top bar, the tab counts and the tab bar. */
export type CallsChrome = { top: CallsTop; counts: CallsCounts };

export type CallsCountsResponse = {
  to_call: number;
  call_backs: number;
  done: number;
};

export type CallsAccount = { initials: string; unread: number };

export function callsCounts(response: CallsCountsResponse): CallsCounts {
  return {
    toCall: response.to_call,
    callBacks: response.call_backs,
    done: response.done,
  };
}

export function callsChrome(
  account: CallsAccount,
  counts: CallsCountsResponse,
): CallsChrome {
  return {
    top: {
      kind: "actions",
      initials: account.initials,
      unread: account.unread,
    },
    counts: callsCounts(counts),
  };
}

// ---- A business waiting for a first call ----

/** Why a business is on the list. */
export const WAITING_REASONS = [
  "asked_for_person",
  "preview_not_opened",
  "offer_ignored",
] as const;
export type WaitingReason = (typeof WAITING_REASONS)[number];

/**
 * What she earns: a sure amount if the owner pays ("if they pay"), or "up to" an amount.
 * `amount` is a non-negative integer number of cents (5000 is R50); anything else is rejected and the row is dropped.
 */
export type EarnResponse = {
  kind: "if_pays" | "up_to";
  amount: number;
  pronoun?: "they" | "she" | "he";
};

const EARN_KINDS = ["if_pays", "up_to"] as const;
const EARN_PRONOUNS = ["they", "she", "he"] as const;

/** Whole rand from cents for the label: 5000 is "50", 5050 is "50.50", 5 is "0.05". */
function randFromCents(cents: number): string {
  const rand = Math.floor(cents / 100);
  const rem = cents % 100;
  return rem === 0 ? String(rand) : `${rand}.${String(rem).padStart(2, "0")}`;
}

/** One waiting business as the server sends it. `waitingMinutes` is how long it has waited for a person. */
export type WaitingResponse = {
  id: string;
  business: string;
  place: string;
  waitingMinutes: number;
  reason: string;
  earn: EarnResponse;
};

/** One row of the "To call" list, ready to draw. */
export type CallRowVm = {
  id: string;
  name: string;
  /** "40 min", "3 hours", "1 day". */
  age: string;
  reason: WaitingReason;
  place: string;
  /** "R50 a month if they pay" or "Up to R100 a month". */
  earn: string;
  href: string;
};

/** "40 min", "1 hour", "3 hours", "1 day", "2 days": how long a business has waited. */
export function waitingAge(minutes: number): string {
  const whole = Math.max(0, Math.floor(minutes));
  if (whole < 60) return t("entrepreneur.calls.ageMinutes", { count: whole });
  const hours = Math.floor(whole / 60);
  if (hours < 24) {
    return hours === 1
      ? t("entrepreneur.calls.ageOneHour")
      : t("entrepreneur.calls.ageHours", { count: hours });
  }
  const days = Math.floor(hours / 24);
  return days === 1
    ? t("entrepreneur.calls.ageOneDay")
    : t("entrepreneur.calls.ageDays", { count: days });
}

/**
 * "R50 a month if they pay", "R50 a month if she pays", "Up to R100 a month", or null when the earn cannot be
 * trusted: the amount is not a non-negative integer number of cents, or the kind or pronoun is not one we know.
 * A null label drops the row, the same way an unknown reason does.
 */
export function earnLabel(earn: EarnResponse): string | null {
  if (!(EARN_KINDS as readonly string[]).includes(earn.kind)) return null;
  if (!Number.isSafeInteger(earn.amount) || earn.amount < 0) return null;
  const amount = randFromCents(earn.amount);
  if (earn.kind === "up_to")
    return t("entrepreneur.calls.earnUpTo", { amount });
  const pronoun = earn.pronoun ?? "they";
  if (!(EARN_PRONOUNS as readonly string[]).includes(pronoun)) return null;
  return t(`entrepreneur.calls.earnIf.${pronoun}`, { amount });
}

const isReason = (value: string): value is WaitingReason =>
  (WAITING_REASONS as readonly string[]).includes(value);

/** Rows in the order the server sent them (longest waiting first is the server's job). A row with a reason we do not know, or an earn we cannot trust, is dropped. */
export function callRows(waiting: readonly WaitingResponse[]): CallRowVm[] {
  const rows: CallRowVm[] = [];
  for (const item of waiting) {
    if (!isReason(item.reason)) continue;
    const earn = earnLabel(item.earn);
    if (earn === null) continue;
    rows.push({
      id: item.id,
      name: item.business,
      age: waitingAge(item.waitingMinutes),
      reason: item.reason,
      place: item.place,
      earn,
      href: CALLS_PATHS.brief(item.id),
    });
  }
  return rows;
}

// ---- "To call" ----

export type CallsVm = { chrome: CallsChrome; rows: CallRowVm[] };

export type CallsResponse = {
  counts: CallsCountsResponse;
  waiting: WaitingResponse[];
};

export function callsVm(
  account: CallsAccount,
  response: CallsResponse,
): CallsVm {
  return {
    chrome: callsChrome(account, response.counts),
    rows: callRows(response.waiting),
  };
}

// ---- Time in Johannesburg ----

/** South Africa is UTC+2 all year, with no summer time, so the local clock is the epoch plus two hours. */
const JOHANNESBURG_OFFSET_MS = 2 * 60 * 60 * 1000;
const DAY_MS = 24 * 60 * 60 * 1000;

/** A moment as Johannesburg's calendar day (days since the epoch), weekday (0 is Sunday) and clock. */
export function johannesburg(epochMs: number): {
  day: number;
  weekday: number;
  clock: string;
} {
  const local = new Date(epochMs + JOHANNESBURG_OFFSET_MS);
  const hours = String(local.getUTCHours()).padStart(2, "0");
  const minutes = String(local.getUTCMinutes()).padStart(2, "0");
  return {
    day: Math.floor((epochMs + JOHANNESBURG_OFFSET_MS) / DAY_MS),
    weekday: local.getUTCDay(),
    clock: `${hours}:${minutes}`,
  };
}

const WEEKDAYS = [
  "sunday",
  "monday",
  "tuesday",
  "wednesday",
  "thursday",
  "friday",
  "saturday",
] as const;
export const weekdayName = (weekday: number): string =>
  t(`entrepreneur.calls.weekdays.${WEEKDAYS[weekday] ?? "sunday"}`);
