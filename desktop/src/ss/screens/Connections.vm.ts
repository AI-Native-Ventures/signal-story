/** How one connection is doing, as the relay stores it (`ss_connections.status`). */
export type ConnectionStatus =
  | "not_connected"
  | "checking"
  | "healthy"
  | "needs_attention";

/** How an account is reached: a key typed into Signal Story, the PayFast account Colony shares, or the browser. */
export type ConnectionMode = "key" | "shared_with_colony" | "by_browser";

/** The headings the board puts the 15 accounts under, in board order. */
export type ConnectionGroupId =
  | "talking_to_people"
  | "money"
  | "finding_businesses"
  | "building_and_hosting"
  | "posting_and_listings"
  | "keeping_watch";

/** One account row. `name`, `usedFor` and `usedBy` are the relay's words (the board's), shown as they come. */
export type ConnectionRow = {
  /** The stored kind, for example `cloudflare`. Passed back to `onOpen` and `onTopUp`. */
  kind: string;
  name: string;
  group: ConnectionGroupId;
  mode: ConnectionMode;
  status: ConnectionStatus;
  usedFor: string;
  usedBy: string;
  /** The address registrar's balance in rand, when its last check reported one. */
  balanceRand?: number;
};

/** The Settings, Connections screen's view model. Rows are in board order, grouped by consecutive `group`. */
export type ConnectionsVm = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** Connected accounts: healthy, or still checking after a first failure. */
  connected: number;
  total: number;
  /** Accounts that need a person (failed their check enough times in a row). */
  needYou: number;
  rows: ConnectionRow[];
};

/** One row of the relay's `GET /api/ss/connections`. Only the fields the screen uses are listed. */
export type ConnectionApiRow = {
  kind: string;
  name: string;
  group: ConnectionGroupId;
  mode: ConnectionMode;
  status: ConnectionStatus;
  usedFor: string;
  usedBy: string;
  detail?: { balanceRand?: unknown } | null;
};

/** The relay's `GET /api/ss/connections` answer. */
export type ConnectionsApiResponse = {
  connected: number;
  needYou: number;
  total: number;
  rows: ConnectionApiRow[];
};

/**
 * The screen's view model from the relay's answer. The counts are the relay's (one grouped query), never
 * recounted from the rows. A balance counts only when the account is connected and the check reported a
 * non-negative number.
 */
export function connectionsVmFromApi(
  api: ConnectionsApiResponse,
  needsCount?: number,
): ConnectionsVm {
  return {
    ...(needsCount ? { needsCount } : {}),
    connected: api.connected,
    total: api.total,
    needYou: api.needYou,
    rows: api.rows.map((row) => {
      const balance = row.detail?.balanceRand;
      const live = row.status !== "not_connected";
      return {
        kind: row.kind,
        name: row.name,
        group: row.group,
        mode: row.mode,
        status: row.status,
        usedFor: row.usedFor,
        usedBy: row.usedBy,
        ...(live && typeof balance === "number" && balance >= 0
          ? { balanceRand: balance }
          : {}),
      };
    }),
  };
}
