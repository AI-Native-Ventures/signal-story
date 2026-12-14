// Home's view model types live in ../shared/home.ts (the api client and the screen both use them); this file adds what only the
// screen needs: the shares and the chart scale worked out from the data.
import type { HomeClients } from "../shared/home.ts";

export { HOME_AGENTS } from "../shared/home.ts";
export type * from "../shared/home.ts";

/** A whole percent of `part` in `whole`, rounded to the nearest, or `null` when there is no whole to take it of. */
export function percentOf(part: number, whole: number): number | null {
  if (whole <= 0) return null;
  return Math.round((part / whole) * 100);
}

/** The width of a bar, 0 to 100, as a share of `whole` (not rounded, so a bar is as long as the number says). */
export function barPercent(part: number, whole: number): number {
  if (whole <= 0) return 0;
  return Math.min(100, Math.max(0, (part / whole) * 100));
}

/** Clients still with us out of those at the start of the month, in percent. `null` when nobody was a client then. */
export function stayedPercent(clients: HomeClients): number | null {
  const left = percentOf(clients.leftThisMonth, clients.monthStart);
  return left === null ? null : 100 - left;
}

/** Clients still to find for the goal; never below zero. */
export function toGo(clients: HomeClients): number {
  return Math.max(0, clients.goal - clients.paying);
}

/**
 * The scale of the revenue line: four gridlines above zero, the step the smallest of 1, 2 or 5 times a power of ten (in rand)
 * that fits the biggest point in four steps. R5,500 gives R2,000 steps and a top of R8,000; nothing yet gives R500 steps.
 */
export function chartScale(maxCents: number): {
  stepCents: number;
  topCents: number;
} {
  const minimum = 50_000;
  const wanted = Math.max(minimum, Math.ceil(maxCents / 4));
  const power = 10 ** Math.floor(Math.log10(wanted));
  const step =
    [1, 2, 5, 10]
      .map((m) => m * power)
      .find((candidate) => candidate >= wanted) ?? wanted;
  return { stepCents: step, topCents: step * 4 };
}

/** The days labelled under the revenue line: the 1st, then every 5th, and the last day of the month. */
export function chartDayTicks(days: number): number[] {
  const ticks = [1];
  for (let day = 5; day < days - 2; day += 5) ticks.push(day);
  if (days > 1) ticks.push(days);
  return ticks;
}

/** The usual close rate as the board words it: 30 percent is "3 in 10". */
export function usualOutOfTen(percent: number): number {
  return Math.round(percent / 10);
}
