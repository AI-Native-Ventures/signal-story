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
 * What a person typed as whole cents: "R1,500", "1500", "R 300", "300.50". Undefined when it is not an amount, or is past
 * what a number holds exactly (an amount must never be rounded).
 */
export function parseRand(text: string): number | undefined {
  const match = /^\s*R?\s*(\d[\d\s,]*)(?:\.(\d{1,2}))?\s*$/i.exec(text);
  if (!match) return undefined;
  const rand = Number((match[1] ?? "").replace(/[\s,]/g, ""));
  const cents = Number((match[2] ?? "").padEnd(2, "0"));
  const total = rand * 100 + cents;
  return Number.isSafeInteger(total) ? total : undefined;
}
