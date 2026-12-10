// How the Entrepreneurs screens write money, days and initials. Money is whole cents (a number holding a whole count of
// cents), so a figure is never rounded: "R6,000", "R12.50". Days arrive as ISO dates ("2026-12-31") and are written without a
// clock, so the day is the same in every time zone (the business runs on Africa/Johannesburg dates).

const MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
] as const;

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
  const name = MONTHS[p.month - 1] ?? "";
  return `${p.day} ${style === "long" ? name : name.slice(0, 3)}`;
}

/** "2026-12" or "2026-12-01" -> "December" (the month's name). */
export function monthName(iso: string): string {
  const p = parts(iso);
  return p ? (MONTHS[p.month - 1] ?? iso) : iso;
}

/** "2026-12" or "2026-12-01" -> "December 2026". */
export function monthYear(iso: string): string {
  const p = parts(iso);
  return p ? `${MONTHS[p.month - 1] ?? ""} ${p.year}` : iso;
}

/** The letters in a round avatar: "Thabo M." -> "TM", "Nomsa Beauty" -> "NB". */
export function initials(name: string): string {
  const letters = name
    .split(/\s+/)
    .filter(Boolean)
    .map((w) => w.charAt(0).toUpperCase());
  if (letters.length === 0) return "";
  if (letters.length === 1) return letters[0] ?? "";
  return `${letters[0]}${letters[letters.length - 1]}`;
}
