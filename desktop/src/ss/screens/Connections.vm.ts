/** How one connection is doing, as the relay stores it (`ss_connections.status`). */
export type ConnectionStatus =
  | "not_connected"
  | "checking"
  | "healthy"
  | "needs_attention";

/** How an account is reached: a key typed into Signal Story, the PayFast account Colony shares, the browser, the Mac (the AI account), or the WhatsApp tokens Colony holds. */
export type ConnectionMode =
  | "key"
  | "shared_with_colony"
  | "by_browser"
  | "linked_to_colony"
  | "on_the_mac";

/** The headings the board puts the 15 accounts under, in board order. */
export type ConnectionGroupId =
  | "talking_to_people"
  | "money"
  | "finding_businesses"
  | "building_and_hosting"
  | "posting_and_listings"
  | "keeping_watch";

/** One account row. The account's name, "Used for" and "Used by" are screen text: the screen reads them from the catalogue under `connections.kinds.<kind>`. */
export type ConnectionRow = {
  /** The stored kind, for example `cloudflare`. Passed back to `onOpen` and `onTopUp`. */
  kind: string;
  group: ConnectionGroupId;
  mode: ConnectionMode;
  status: ConnectionStatus;
  /** The address registrar's balance in rand, when its last check reported one. */
  balanceRand?: number;
  /** A note the last passing check left (for example `key_send_only`): the account works, with a caveat to read. */
  note?: string;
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
  group: ConnectionGroupId;
  mode: ConnectionMode;
  status: ConnectionStatus;
  detail?: { balanceRand?: unknown; note?: unknown } | null;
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
      const note = row.detail?.note;
      const live = row.status !== "not_connected";
      return {
        kind: row.kind,
        group: row.group,
        mode: row.mode,
        status: row.status,
        ...(live && typeof balance === "number" && balance >= 0
          ? { balanceRand: balance }
          : {}),
        ...(live && typeof note === "string" ? { note } : {}),
      };
    }),
  };
}
