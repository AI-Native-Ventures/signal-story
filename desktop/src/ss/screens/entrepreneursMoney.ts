// Money on the Entrepreneurs screens (Commission, Payouts, the two Settings pages). Every amount arrives as whole cents (a
// safe integer) and is only ever shown, never worked out here: no sum, no share and no rounding happens in a screen. Totals,
// shares and earnings come from the server's own numbers in the view model.

/** Whole cents as the boards write them: "R1,800", and "R26.67" when the amount is not whole rand. */
export function formatRand(cents: number): string {
  if (!Number.isSafeInteger(cents))
    throw new Error(`not whole cents: ${cents}`);
  const sign = cents < 0 ? "-" : "";
  const abs = Math.abs(cents);
  const rand = Math.trunc(abs / 100);
  const rest = abs % 100;
  const grouped = String(rand).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return `${sign}R${grouped}${rest === 0 ? "" : `.${String(rest).padStart(2, "0")}`}`;
}

/** Basis points as the whole percent the boards write: 1000 is "10%". A share that is not a whole percent shows its decimals. */
export function formatPercent(bps: number): string {
  if (!Number.isSafeInteger(bps))
    throw new Error(`not whole basis points: ${bps}`);
  const whole = Math.trunc(bps / 100);
  const rest = Math.abs(bps % 100);
  return rest === 0
    ? `${whole}%`
    : `${whole}.${String(rest).padStart(2, "0").replace(/0$/, "")}%`;
}
