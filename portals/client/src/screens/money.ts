/**
 * Rand as the boards write it. Money is whole cents everywhere (i64 on the server); text is for the screen only, and
 * the screen never does money math: every amount arrives ready-made from the server and is only shown through here.
 * `formatRand(150000)` is "R1,500", `formatRand(36667)` is "R366.67" (cents show only when there are some).
 *
 * Waiver: the shared @signal-story/i18n formatMoney and plural helpers are not used in the screens because the screen
 * scan allows only { t } from @signal-story/i18n there and refuses the /format and /plural subpath imports
 * (tools/pixel/ss-screen-rules.mjs, packages/i18n/README.md); this copy is pinned by money.test.ts instead.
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
