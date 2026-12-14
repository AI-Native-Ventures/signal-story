/**
 * The Alerts page (board entrepreneur/Alerts): what happened to the person's clients and calls, newest first, with an
 * orange dot on the ones nobody has opened, and a switch that also sends them on WhatsApp (PATCH /api/ss/team/me
 * { notifyWhatsapp }). The rows are the server's (ss_entrepreneur_alerts: kind, title, detail, link, created time, read time);
 * the screen only orders them and says how long ago each was.
 */

/** What an alert is about, which picks its picture. */
export type AlertKind =
  | "client_paid"
  | "question"
  | "call_back"
  | "new_calls"
  | "payout";

export type AlertRow = {
  id: string;
  kind: AlertKind;
  /** The server's words, shown as given: "Corner Bakery paid". */
  title: string;
  /** The line under the title: "You now earn R50 a month". */
  detail: string;
  /** When it was raised, an ISO time (UTC). */
  at: string;
  /** Nobody has opened it yet: the orange dot and the bold title. */
  unread: boolean;
  /** Where it goes. */
  href: string;
};

/** Why the last change of the WhatsApp switch failed. null: nothing failed. */
export type AlertsProblem = "save" | null;

export type AlertsVm = {
  /** Where the back arrow goes: the calls list. */
  backHref: string;
  /** The top bar's three links: help, alerts and the account. */
  helpHref: string;
  alertsHref: string;
  accountHref: string;
  /** The person's initials, shown on the account link. */
  initials: string;
  /** The time the ages are counted from, an ISO time. The server sends it, so the test clock moves it too. */
  now: string;
  rows: AlertRow[];
  /** The switch: also send these on WhatsApp. */
  notifyWhatsapp: boolean;
  /** The change is on its way to the server: the switch shows the loading look and ignores taps. */
  saving: boolean;
  problem: AlertsProblem;
};

/** How many alerts nobody has opened. It is the number on the bell. */
export function unreadCount(rows: readonly AlertRow[]): number {
  return rows.filter((row) => row.unread).length;
}

/** Newest first. Two alerts raised in the same instant keep a steady order by id. */
export function newestFirst(rows: readonly AlertRow[]): AlertRow[] {
  return [...rows].sort(
    (a, b) =>
      Date.parse(b.at) - Date.parse(a.at) ||
      (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
  );
}

/** How long ago an alert was, as the parts the screen turns into words. */
export type Age =
  | { kind: "now" }
  | { kind: "minutes"; n: number }
  | { kind: "hours"; n: number }
  | { kind: "today" }
  | { kind: "date"; day: number; month: number };

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
/** South Africa is UTC+2 all year, with no daylight saving. */
const SAST = 2 * HOUR;

/** The South African calendar day an instant falls on, as a whole number of days. */
const dayNumber = (ms: number) => Math.floor((ms + SAST) / (24 * HOUR));

/**
 * Under a minute is "now", under an hour minutes ("10 min"), under six hours whole hours ("3 hours"), the rest of today
 * "Today", and any other day its date ("30 Nov"). An alert from the future (the clocks differ a little) is "now".
 */
export function ageOf(at: string, now: string): Age {
  const then = Date.parse(at);
  const here = Date.parse(now);
  if (!Number.isFinite(then) || !Number.isFinite(here))
    return { kind: "today" };
  const age = here - then;
  if (age < MINUTE) return { kind: "now" };
  if (age < HOUR) return { kind: "minutes", n: Math.floor(age / MINUTE) };
  if (age < 6 * HOUR) return { kind: "hours", n: Math.floor(age / HOUR) };
  if (dayNumber(then) === dayNumber(here)) return { kind: "today" };
  const local = new Date(then + SAST);
  return {
    kind: "date",
    day: local.getUTCDate(),
    month: local.getUTCMonth() + 1,
  };
}

/** The body of PATCH /api/ss/team/me for the switch as it now stands. */
export function notifyBody(vm: AlertsVm): { notifyWhatsapp: boolean } {
  return { notifyWhatsapp: vm.notifyWhatsapp };
}

/** The switch was tapped: it turns at once and waits for the server. A tap while a change is on its way does nothing. */
export function notifyToggled(vm: AlertsVm): AlertsVm {
  if (vm.saving) return vm;
  return {
    ...vm,
    notifyWhatsapp: !vm.notifyWhatsapp,
    saving: true,
    problem: null,
  };
}

/** The server kept the change. */
export function notifySaved(vm: AlertsVm): AlertsVm {
  return { ...vm, saving: false, problem: null };
}

/** The server did not keep the change: the switch goes back to where it was and the page says so. */
export function notifyFailed(vm: AlertsVm): AlertsVm {
  if (!vm.saving) return vm;
  return {
    ...vm,
    notifyWhatsapp: !vm.notifyWhatsapp,
    saving: false,
    problem: "save",
  };
}
