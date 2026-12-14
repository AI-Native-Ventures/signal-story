// Times and money for the call screens (brief, history, result, call back, chat). Every time is Africa/Johannesburg
// (UTC+2, no daylight saving), and every rand amount is whole cents with integer arithmetic only.
//
// Day names, month names and clock text come from Intl in the page language (English until Phase 6), so no word of
// them is written here. The helpers are plain functions of their arguments (the clock is passed in), so a screen stays
// a pure function of its view model.

/** The zone every time on these screens is shown in. */
export const ZONE = "Africa/Johannesburg";

/** South Africa has no daylight saving, so the offset never changes. */
const OFFSET_MINUTES = 120;
const MINUTE_MS = 60_000;
const DAY_MS = 86_400_000;

/** The page language for dates. English until Phase 6 gives the portal a language. */
export const DATE_LOCALE = "en-GB";

/** An ISO time (with an offset) as milliseconds. A time that does not parse is a bug in the data, so it throws. */
export function instant(iso: string): number {
  const ms = Date.parse(iso);
  if (!Number.isFinite(ms)) throw new Error(`not a time: ${iso}`);
  return ms;
}

/** The Johannesburg calendar day of an instant, as a whole number of days (equal for two times on the same day). */
export function dayNumber(ms: number): number {
  return Math.floor((ms + OFFSET_MINUTES * MINUTE_MS) / DAY_MS);
}

/** Are the two times on the same Johannesburg day? */
export function sameDay(aIso: string, bIso: string): boolean {
  return dayNumber(instant(aIso)) === dayNumber(instant(bIso));
}

function format(
  ms: number,
  options: Intl.DateTimeFormatOptions,
  locale: string,
): string {
  return new Intl.DateTimeFormat(locale, { timeZone: ZONE, ...options }).format(
    new Date(ms),
  );
}

/** "4 December". */
export function dayLong(iso: string, locale: string = DATE_LOCALE): string {
  return format(instant(iso), { day: "numeric", month: "long" }, locale);
}

/** "December": the month of an instant, in Johannesburg. */
export function monthLong(iso: string, locale: string = DATE_LOCALE): string {
  return format(instant(iso), { month: "long" }, locale);
}

/** "30 Nov". */
export function dayShort(iso: string, locale: string = DATE_LOCALE): string {
  return format(instant(iso), { day: "numeric", month: "short" }, locale);
}

/** The Johannesburg wall time of an instant as "2026-12-08T09:12", for a `datetime` attribute: the zone is applied to the instant, not taken from how the instant was written. */
export function wallTime(iso: string): string {
  const local = new Date(instant(iso) + OFFSET_MINUTES * MINUTE_MS);
  const date = `${local.getUTCFullYear()}-${two(local.getUTCMonth() + 1)}-${two(local.getUTCDate())}`;
  return `${date}T${two(local.getUTCHours())}:${two(local.getUTCMinutes())}`;
}

/** "09:12", 24 hour. */
export function clock(iso: string, locale: string = DATE_LOCALE): string {
  return format(
    instant(iso),
    { hour: "2-digit", minute: "2-digit", hourCycle: "h23" },
    locale,
  );
}

/** "Wed". */
export function weekdayShort(ms: number, locale: string = DATE_LOCALE): string {
  return format(ms, { weekday: "short" }, locale);
}

/** The day of the month, in Johannesburg. */
export function dateOfMonth(ms: number): number {
  return new Date(ms + OFFSET_MINUTES * MINUTE_MS).getUTCDate();
}

const two = (n: number) => String(n).padStart(2, "0");

/**
 * The time at `hour:00` on the Johannesburg day that is `daysAhead` days after the day of `nowMs`, as ISO with the
 * +02:00 offset, for example "2026-12-09T14:00:00+02:00".
 */
export function johannesburgIso(
  nowMs: number,
  daysAhead: number,
  hour: number,
): string {
  const local = new Date(
    nowMs + OFFSET_MINUTES * MINUTE_MS + daysAhead * DAY_MS,
  );
  const date = `${local.getUTCFullYear()}-${two(local.getUTCMonth() + 1)}-${two(local.getUTCDate())}`;
  return `${date}T${two(hour)}:00:00+02:00`;
}

/** The instant `days` whole days after `ms` (a day is 24 hours: there is no daylight saving to work around). */
export function addDays(ms: number, days: number): number {
  return ms + days * DAY_MS;
}
