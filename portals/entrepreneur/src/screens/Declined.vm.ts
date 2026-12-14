/**
 * "Not this time" (board entrepreneur/Declined): the answer to an application. The reason is the sentence the person at
 * the office wrote, shown as given. `applyAgainFrom` is the day (YYYY-MM-DD, South African time) the server lets this
 * number apply again (ss_entrepreneurs.apply_again_from).
 */
export type DeclinedVm = {
  /** The person's name as it shows at the top right, for example "Nandi P.". */
  name: string;
  /** The reason, a sentence or two. Empty when the office wrote none. */
  reason: string;
  /** The first day they may apply again, for example "2027-01-08". */
  applyAgainFrom: string;
};

/** The first word of a name: "Nandi P." is "Nandi". */
export function firstName(name: string): string {
  return name.trim().split(/\s+/)[0] ?? "";
}

/** A calendar day split into its parts, month from 1 to 12. null for anything that is not a real YYYY-MM-DD day. */
export function dayOf(iso: string): { day: number; month: number } | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (match === null) return null;
  const [year, month, day] = [
    Number(match[1]),
    Number(match[2]),
    Number(match[3]),
  ];
  // Month and day are checked on a UTC date, which has no daylight saving to move a day.
  const date = new Date(Date.UTC(year, month - 1, day));
  const real =
    date.getUTCFullYear() === year &&
    date.getUTCMonth() === month - 1 &&
    date.getUTCDate() === day;
  return real ? { day, month } : null;
}
