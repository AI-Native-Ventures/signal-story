/**
 * Rand as the boards write it. Money is whole cents everywhere (i64 on the server); text is for the screen only.
 * `formatRand(150000)` is "R1,500", `formatRand(36667)` is "R366.67" (cents show only when there are some).
 */
export function formatRand(cents: number): string {
  const sign = cents < 0 ? "-" : "";
  const abs = Math.abs(cents);
  const rand = Math.trunc(abs / 100);
  const rest = abs % 100;
  const grouped = String(rand).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return rest === 0
    ? `${sign}R${grouped}`
    : `${sign}R${grouped}.${String(rest).padStart(2, "0")}`;
}

/**
 * What a person typed as whole cents, South African style, or undefined when it is not one amount it can read with certainty
 * (an amount must never be guessed or rounded):
 * - the whole rand may be grouped in threes with commas or spaces, one kind only: "R1,500", "1 500", "R1 500 000";
 * - cents follow a dot or a trailing comma and are one or two digits: "R1,500.50", "R1 500,50", "R2,50" (R2.50), "3,00", "1,5" (R1.50);
 * - a comma counts as the decimal mark only when the rand before it has no comma ("1,500,50" is refused), and a comma
 *   followed by exactly three digits is a group ("1,500" is R1,500, never R1.50);
 * - anything else is refused: "1,5,0", "1,50,000", "1.500,50", "1,50.20", "R300x".
 */
export function parseRand(text: string): number | undefined {
  const match =
    /^\s*R?\s*(\d{1,3}(?:[ ,]\d{3})+|\d+)(?:([.,])(\d{1,2}))?\s*$/i.exec(text);
  if (!match) return undefined;
  const whole = match[1] ?? "";
  const mark = match[2];
  const groups = new Set(whole.replace(/\d/g, ""));
  if (groups.size > 1) return undefined;
  if (mark === "," && groups.has(",")) return undefined;
  const rand = Number(whole.replace(/[ ,]/g, ""));
  const cents = Number((match[3] ?? "").padEnd(2, "0"));
  const total = rand * 100 + cents;
  return Number.isSafeInteger(total) ? total : undefined;
}
