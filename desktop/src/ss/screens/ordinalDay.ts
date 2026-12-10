/**
 * A day of the month with its English ordinal: 1 as "1st", 2 as "2nd", 3 as "3rd", 11 as "11th", 22 as "22nd", 25 as "25th".
 * The words of the board's notes ("A cycle runs from the 26th to the 25th"). English only: another language needs its own
 * rule, which belongs in its strings.
 */
export function ordinalDay(n: number): string {
  const lastTwo = n % 100;
  if (lastTwo >= 11 && lastTwo <= 13) return `${n}th`;
  const suffix = ({ 1: "st", 2: "nd", 3: "rd" } as Record<number, string>)[
    n % 10
  ];
  return `${n}${suffix ?? "th"}`;
}
