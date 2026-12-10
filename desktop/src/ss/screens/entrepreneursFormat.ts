// How the Entrepreneurs screens write money, days and initials. Money is whole cents (a number holding a whole count of
// cents), so a figure is never rounded: "R6,000", "R12.50". Days arrive as ISO dates ("2026-12-31") and are written without a
// clock, so the day is the same in every time zone (the business runs on Africa/Johannesburg dates).

import { t } from "@signal-story/i18n";

/**
 * The language the month names are written in. The screens have no app locale setting yet (the other ss screens fix theirs the
 * same way, see Lead.tsx), so this is the one place to change when there is one. The ORDER of day, month and year is not
 * here: it is in the catalogue (`p5.entrepreneurs.format.*`), so another language can word it its own way.
 */
const LOCALE = "en-US";

// A month name has no year or zone of its own: dates arrive as plain ISO dates, so UTC keeps the day the same everywhere.
const MONTH_NAME = {
  long: new Intl.DateTimeFormat(LOCALE, { month: "long", timeZone: "UTC" }),
  short: new Intl.DateTimeFormat(LOCALE, { month: "short", timeZone: "UTC" }),
};

/** Month 1 to 12 -> its name in the app language, long ("December") or short ("Dec"). */
function nameOfMonth(month: number, style: "long" | "short"): string {
  return MONTH_NAME[style].format(new Date(Date.UTC(2000, month - 1, 1)));
}

/** 600000 -> "R6,000"; 1250 -> "R12.50". Whole cents only, no floating point. */
export function rand(cents: number): string {
  const sign = cents < 0 ? "-" : "";
  const abs = Math.abs(Math.trunc(cents));
  const whole = String(Math.floor(abs / 100)).replace(
    /\B(?=(\d{3})+(?!\d))/g,
    ",",
  );
  const rest = abs % 100;
  return rest === 0
    ? `${sign}R${whole}`
    : `${sign}R${whole}.${String(rest).padStart(2, "0")}`;
}

/** "2026-12-31" or "2026-12" -> its year, month and day (day 1 for a month alone), or null when it is not a date. */
function parts(
  iso: string,
): { year: number; month: number; day: number } | null {
  const m = /^(\d{4})-(\d{2})(?:-(\d{2}))?/.exec(iso);
  if (!m) return null;
  const month = Number(m[2]);
  if (month < 1 || month > 12) return null;
  return { year: Number(m[1]), month, day: m[3] ? Number(m[3]) : 1 };
}

/** "2026-12-31" -> "31 December" (long) or "31 Dec" (short). A string that is no date is returned as it is. */
export function day(iso: string, style: "long" | "short" = "long"): string {
  const p = parts(iso);
  if (!p) return iso;
  return t("p5.entrepreneurs.format.dayMonth", {
    day: p.day,
    month: nameOfMonth(p.month, style),
  });
}

/** "2026-12" or "2026-12-01" -> "December" (the month's name). */
export function monthName(iso: string): string {
  const p = parts(iso);
  return p ? nameOfMonth(p.month, "long") : iso;
}

/** "2026-12" or "2026-12-01" -> "December 2026". */
export function monthYear(iso: string): string {
  const p = parts(iso);
  return p
    ? t("p5.entrepreneurs.format.monthYear", {
        month: nameOfMonth(p.month, "long"),
        year: p.year,
      })
    : iso;
}

/** The letters in a round avatar: the first letters of the first two words: "Thabo M." -> "TM", "Royal Funeral Services" -> "RF". */
export function initials(name: string): string {
  const letters = name
    .split(/\s+/)
    .filter(Boolean)
    .map((w) => w.charAt(0).toUpperCase());
  if (letters.length === 0) return "";
  return letters.slice(0, 2).join("");
}
