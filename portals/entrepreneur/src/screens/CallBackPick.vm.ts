import {
  addDays,
  dateOfMonth,
  instant,
  johannesburgIso,
  weekdayShort,
} from "./callTime.ts";

/** The day picked: Today (0) or one of the next days, or "other" for a day typed in. */
export type CallBackDay = number | "other";

/** How many day tiles come from the calendar: today and the next three. The fifth tile is "Other". */
export const DAY_TILE_COUNT = 4;

/** How far ahead "Other" may go, in days. */
export const OTHER_DAY_LIMIT = 90;

/**
 * entrepreneur/CallBackPick (`/calls/{id}/result/back`): when to call this owner back. The screen keeps what has been picked
 * and starts from `day`, `hour`, `otherDay` and `note`; it starts over when the call changes.
 */
export type CallBackPickVm = {
  /** The call, for example "c-41". */
  callId: string;
  /** Where the back arrow goes (the result page). */
  backHref: string;
  /** The signed-in person's initials, for the account link in the top bar. */
  initials: string;
  /** Alerts nobody has opened. Above 0 the bell has the orange dot. */
  unread: number;
  /** The business to call back. */
  business: string;
  /** The time now, ISO with the +02:00 offset. The days count from it, and a time already gone today cannot be picked. */
  now: string;
  /** The hours that can be picked, for example 9 to 16 for 09:00 to 16:00. */
  hours: number[];
  /** The day the form starts on. Null: none yet. */
  day: CallBackDay | null;
  /** What the "Other" day starts with, written 2026-12-14. */
  otherDay: string;
  /** The hour the form starts on. Null: none yet. */
  hour: number | null;
  /** What the note starts with. */
  note: string;
};

/** One day tile: today and the days after it. */
export type DayTileVm = { offset: number; weekday: string; date: number };

/** The four tiles counted from `now` in Johannesburg. The weekday is in the page language (Today is written by the screen). */
export function dayTiles(nowIso: string): DayTileVm[] {
  const now = instant(nowIso);
  return Array.from({ length: DAY_TILE_COUNT }, (_, offset) => {
    const at = addDays(now, offset);
    return { offset, weekday: weekdayShort(at), date: dateOfMonth(at) };
  });
}

/** A day written 2026-12-14 as year, month and day, or null when it is not a real day. */
export function parseOtherDay(
  text: string,
): { year: number; month: number; day: number } | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text.trim());
  if (m === null) return null;
  const year = Number(m[1]);
  const month = Number(m[2]);
  const day = Number(m[3]);
  const check = new Date(Date.UTC(year, month - 1, day));
  const real =
    check.getUTCFullYear() === year &&
    check.getUTCMonth() === month - 1 &&
    check.getUTCDate() === day;
  return real ? { year, month, day } : null;
}

const two = (n: number) => String(n).padStart(2, "0");

/**
 * The ISO time to save, in Africa/Johannesburg: "2026-12-09T14:00:00+02:00" for Wednesday at 14:00. Null while the day or the
 * hour is not picked, when "Other" is not a real day, when the time is not after `now`, or when "Other" is more than 90
 * days ahead.
 */
export function callBackAt(
  nowIso: string,
  day: CallBackDay | null,
  otherDay: string,
  hour: number | null,
): string | null {
  if (day === null || hour === null) return null;
  const now = instant(nowIso);
  let iso: string;
  if (day === "other") {
    const parsed = parseOtherDay(otherDay);
    if (parsed === null) return null;
    iso = `${parsed.year}-${two(parsed.month)}-${two(parsed.day)}T${two(hour)}:00:00+02:00`;
  } else {
    iso = johannesburgIso(now, day, hour);
  }
  const at = instant(iso);
  if (at <= now || at > addDays(now, OTHER_DAY_LIMIT + 1)) return null;
  return iso;
}

/** Is the hour already gone on the day picked? Only today has hours that are gone. */
export function hourGone(
  nowIso: string,
  day: CallBackDay | null,
  hour: number,
): boolean {
  if (day !== 0) return false;
  return instant(johannesburgIso(instant(nowIso), 0, hour)) <= instant(nowIso);
}

/** What the page posts with result call_back: POST /api/ss/team/calls/{callId}/result { result, note?, callBackAt }. */
export type CallBackPayload = {
  result: "call_back";
  callBackAt: string;
  note?: string;
};

/** The post body for the form as it stands, or null while Save is not allowed. */
export function callBackPayload(
  nowIso: string,
  day: CallBackDay | null,
  otherDay: string,
  hour: number | null,
  note: string,
): CallBackPayload | null {
  const at = callBackAt(nowIso, day, otherDay, hour);
  if (at === null) return null;
  const trimmed = note.trim();
  return trimmed === ""
    ? { result: "call_back", callBackAt: at }
    : { result: "call_back", callBackAt: at, note: trimmed };
}
