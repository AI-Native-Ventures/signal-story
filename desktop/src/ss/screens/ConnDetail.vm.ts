/**
 * How the account is doing, as the connection pages show it. The relay's `healthy` is "connected" here. Only a key-only
 * connect sheet (ConnKey) is ever drawn `not_connected`: the other pages have nothing to show before the account is linked.
 */
export type ConnDetailStatus =
  | "connected"
  | "checking"
  | "needs_attention"
  | "not_connected";

/** One figure in the row under the title. The words are already in the page's language. */
export type ConnTile = {
  id: string;
  label: string;
  value: string;
  caption?: string;
};

/** One line of "What agents may do" or "Who can send": the words, and whether it is allowed. */
export type ConnRule = {
  id: string;
  label: string;
  detail?: string;
  allowed: boolean;
};

/** A page of a list on a connection page, read by keyset. The counts come from the relay, never from the rows. */
export type ConnPage = {
  from: number;
  to: number;
  total: number;
  hasPrevious: boolean;
  hasNext: boolean;
};

/** The pieces of the relay's `GET /api/ss/connections` row that the connection pages use. */
export type ConnectionRowLike = {
  kind: string;
  status: string;
  lastErrorCode?: string | null;
  detail?: Record<string, unknown> | null;
};

/** The relay's status word as the page's badge: `healthy` is shown as connected. `not_connected` has no page. */
export function connDetailStatus(status: string): ConnDetailStatus {
  if (status === "needs_attention") return "needs_attention";
  if (status === "checking") return "checking";
  return "connected";
}

/** A non-empty string from the check's detail, or `undefined`. */
export function detailText(
  detail: Record<string, unknown> | null | undefined,
  key: string,
): string | undefined {
  const value = detail?.[key];
  return typeof value === "string" && value !== "" ? value : undefined;
}
