/** The three banners the Home screen draws: a live site, a failed payment (the site is still up) and a paused site. */
export type HomeState = "live" | "failed" | "paused";

/**
 * Home's view model. One layout, one banner on top that depends on `state`, then the six rows.
 * Plan gap G1: the server also has "taken_down" and "ended"; both are drawn with the paused layout (see `homeStateOf`).
 */
export type HomeVm = {
  state: HomeState;
  /** The business name, the grey name in the top bar. */
  business: string;
  /** The website address as shown, for example "kasicoals.co.za". */
  address: string;
  /** What the owner pays to switch a paused site back on, in whole cents (50000 is "R500"). */
  dueCents: number;
  /** In a failed state: days until we try the card again. Null when no retry is booked. */
  nextRetryInDays: number | null;
  /** Posts that are ready and not yet seen. */
  newPosts: number;
  /** Messages from us that are not yet read. */
  newMessages: number;
};

/** The states the server can report for a client's website (plan gap G1 adds the last two). */
export type ServerSiteState =
  | "live"
  | "cancel_pending"
  | "failed"
  | "paused"
  | "taken_down"
  | "ended";

/**
 * The banner state for a server state. A pending cancel is still a live site, so it shows the normal Home. A site that was
 * taken down, or whose plan has ended, shows the paused layout (the only drawn state where visitors cannot see the site).
 * A state this build does not know throws, so a new server state is noticed when it is wired and never drawn wrongly.
 */
export function homeStateOf(server: ServerSiteState): HomeState {
  switch (server) {
    case "live":
    case "cancel_pending":
      return "live";
    case "failed":
      return "failed";
    case "paused":
    case "taken_down":
    case "ended":
      return "paused";
    default:
      throw new Error(`unknown site state: ${String(server)}`);
  }
}

/**
 * Rand as the boards write it, from whole cents: 50000 is "R500", 150000 is "R1,500", 36667 is "R366.67" (cents show only
 * when there are some). Display only: no money is computed here. Waiver (fix round 1): the shared i18n formatter
 * (packages/i18n/src/format.ts formatMoney) cannot be imported here, because the screen scan
 * (tools/pixel/ss-screen-rules.mjs, run by portals/client/tests/unit/harness.test.ts) allows a screen or view model to
 * import exactly { t } from "@signal-story/i18n" and no subpath. This writes the same English text; the catalogue is
 * English only until Phase 6, so the French separators in formatMoney are not reachable from a screen yet either.
 */
export function formatRand(cents: number): string {
  if (!Number.isSafeInteger(cents)) {
    throw new Error(`money must be a whole number of cents: ${cents}`);
  }
  const sign = cents < 0 ? "-" : "";
  const abs = Math.abs(cents);
  const rand = Math.trunc(abs / 100);
  const rest = abs % 100;
  const grouped = String(rand).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return rest === 0
    ? `${sign}R${grouped}`
    : `${sign}R${grouped}.${String(rest).padStart(2, "0")}`;
}
