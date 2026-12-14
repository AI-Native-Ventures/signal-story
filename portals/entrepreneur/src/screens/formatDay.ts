/**
 * A calendar day as the boards write it: "12 November". The server sends a plain date ("2026-11-12": a Johannesburg
 * day, no time), so the day is read as that date and is never moved by the viewer's time zone. The month name follows
 * the language the portal sets (English now, French in Phase 6).
 */
const PLAIN_DATE = /^(\d{4})-(\d{2})-(\d{2})$/;

function utcDate(isoDate: string): Date {
  const m = PLAIN_DATE.exec(isoDate);
  if (m === null)
    throw new Error(`a plain date (YYYY-MM-DD) is needed, got ${isoDate}`);
  return new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3])));
}

export function formatDay(isoDate: string, locale = "en-ZA"): string {
  return new Intl.DateTimeFormat(locale, {
    day: "numeric",
    month: "long",
    timeZone: "UTC",
  }).format(utcDate(isoDate));
}

/** A day with the short month, as the narrow lines write it: "22 Dec". The day never gets a leading zero. */
export function formatDayShort(isoDate: string, locale = "en-ZA"): string {
  const date = utcDate(isoDate);
  const month = new Intl.DateTimeFormat(locale, {
    month: "short",
    timeZone: "UTC",
  }).format(date);
  return `${date.getUTCDate()} ${month}`;
}

/** The month name alone ("November") for a plain date. */
export function formatMonth(isoDate: string, locale = "en-ZA"): string {
  return new Intl.DateTimeFormat(locale, {
    month: "long",
    timeZone: "UTC",
  }).format(utcDate(isoDate));
}
