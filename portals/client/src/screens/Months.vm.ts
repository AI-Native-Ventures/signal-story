/**
 * client/Months: every month since the owner joined. The screen draws one grid per year, newest year first. A month before
 * the join month is dimmed and cannot be opened. A month after the current month is not drawn at all. The current month
 * is the accent tile.
 */
export type MonthsVm = {
  /** The business name, the grey name in the top bar. */
  business: string;
  /** The month the owner is in now, as "YYYY-MM" (Africa/Johannesburg), for example "2026-12". */
  currentMonth: string;
  /** The month the owner joined, as "YYYY-MM", for example "2025-09". */
  joinedMonth: string;
  /** Where the back arrow goes: the weeks of the month the owner came from. */
  backHref: string;
};

/** Where a month's weeks are. */
export function monthHref(year: number, month: number): string {
  return `/posts/weeks/${year}-${String(month).padStart(2, "0")}`;
}

/** "YYYY-MM" as a year and a month 1 to 12, or an error for text that is not one. */
export function parseYearMonth(text: string): { year: number; month: number } {
  const match = /^(\d{4})-(0[1-9]|1[0-2])$/.exec(text);
  if (match === null) throw new Error(`not a month: ${text} (use YYYY-MM)`);
  return { year: Number(match[1]), month: Number(match[2]) };
}
