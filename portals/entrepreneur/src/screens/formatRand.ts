/**
 * Money as the boards write it: whole rand without cents ("R800", "R1,050"), otherwise two digits of cents ("R26.67").
 * It works on whole cents with integer arithmetic only: no division of money, no floating point, nothing rounded here.
 * The server rounds (half up) before it sends a figure; the screen only writes it down.
 */
export function formatRand(cents: number): string {
  if (!Number.isSafeInteger(cents))
    throw new Error(`formatRand needs whole cents, got ${cents}`);
  const negative = cents < 0;
  const abs = negative ? -cents : cents;
  const rest = abs % 100;
  // Whole rand by integer subtraction: (abs - rest) is a multiple of 100 within safe-integer range, so the
  // division is exact and never needs floating point rounding to land on the rand part.
  const rand = (abs - rest) / 100;
  const grouped = String(rand).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const tail = rest === 0 ? "" : `.${String(rest).padStart(2, "0")}`;
  return `${negative ? "-" : ""}R${grouped}${tail}`;
}
