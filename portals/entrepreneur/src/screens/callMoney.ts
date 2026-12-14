// Rand amounts on the call screens. Money is whole cents and the maths here is integer only: no division into
// floating point, no rounding of a fraction. The page shows whole rands ("R50", "R1,050") and cents only when there are
// some ("R26.67"), as the boards do.

/** 5000 is "R50", 105000 is "R1,050", 2667 is "R26.67". A negative amount keeps its sign: "-R50". */
export function formatRand(cents: number): string {
  if (!Number.isSafeInteger(cents))
    throw new Error(`not whole cents: ${cents}`);
  const sign = cents < 0 ? "-" : "";
  const abs = Math.abs(cents);
  const rem = abs % 100;
  const rands = (abs - rem) / 100;
  const grouped = String(rands).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return `${sign}R${grouped}${rem === 0 ? "" : `.${String(rem).padStart(2, "0")}`}`;
}
