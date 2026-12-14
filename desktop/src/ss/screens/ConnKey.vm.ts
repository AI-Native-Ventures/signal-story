import {
  type ConnDetailStatus,
  type ConnectionRowLike,
  connDetailStatus,
} from "./ConnDetail.vm.ts";

/** The two accounts that connect with a key and nothing else (Phase 2): Outscraper finds businesses, Logo.dev draws logos. */
export type ConnKeyKind = "outscraper" | "logo_dev";

/** The setting that carries the daily cap in the connection's `config`. */
export const DAILY_SPEND_CAP_KEY = "daily_spend_cap";

/** Outscraper's one setting: the most Scout may spend in a day, in whole rand. `null` is no cap. */
export type ConnKeyConfig = { daily_spend_cap: number | null };

/**
 * What the page hands to the server when it is saved. A part that was not touched is absent, so saving a new key never
 * rewrites the cap and saving the cap never needs the key again (the server keeps what it holds for an absent part).
 */
export type ConnKeyInput = {
  /** The key, trimmed. Absent when only the settings changed. */
  secret?: string;
  /** The account's settings. Absent when they were not touched, and always absent for Logo.dev (it has none). */
  config?: ConnKeyConfig;
};

/**
 * The key-only connect page's view model. There is never a key in it: a saved key is only ever `last4`, the last four
 * characters the relay keeps for display, and the field is never filled from the view model.
 */
export type ConnKeyVm = {
  kind: ConnKeyKind;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** `not_connected` while no key is saved: the page is then the connect sheet. */
  status: ConnDetailStatus;
  /** The failure code of the last check, shown while the account needs a person. */
  errorCode?: string;
  /** The last four characters of the saved key. Absent when no key is saved. */
  last4?: string;
  /** When the last check ran, an ISO instant; the page shows it in Johannesburg time. */
  lastCheckedAt?: string;
  /** Outscraper only: the daily cap in whole rand that is saved, when the relay reports it. Absent: not reported or no cap. */
  dailySpendCap?: number;
};

/** What the page reads from the relay's connection row. */
export type ConnKeyRow = ConnectionRowLike & {
  secretLast4?: string | null;
  lastCheckedAt?: string | null;
  config?: Record<string, unknown> | null;
};

function text(value: unknown): string | undefined {
  return typeof value === "string" && value !== "" ? value : undefined;
}

/** The page's view model from the relay's `GET /api/ss/connections` row for `kind` (or none: nothing connected yet). */
export function connKeyVmFromRow(
  kind: ConnKeyKind,
  row: ConnKeyRow | undefined,
  needsCount?: number,
): ConnKeyVm {
  const cap = row?.config?.[DAILY_SPEND_CAP_KEY];
  // The relay keeps only the last four; cut again here so a longer value can never reach the page.
  const last4 = text(row?.secretLast4)?.slice(-4);
  const lastCheckedAt = text(row?.lastCheckedAt);
  const connected = row !== undefined && row.status !== "not_connected";
  return {
    kind,
    ...(needsCount ? { needsCount } : {}),
    status: connected ? connDetailStatus(row.status) : "not_connected",
    ...(row?.lastErrorCode ? { errorCode: row.lastErrorCode } : {}),
    ...(last4 ? { last4 } : {}),
    ...(lastCheckedAt ? { lastCheckedAt } : {}),
    ...(kind === "outscraper" && typeof cap === "number"
      ? { dailySpendCap: cap }
      : {}),
  };
}

/**
 * The daily cap as typed: whole rand, `0` meaning no cap. Returns the value to save (`null` is no cap), or `undefined`
 * when the text is not a whole number from 0 to 1,000,000.
 */
export function parseSpendCap(typed: string): number | null | undefined {
  const digits = typed.trim();
  if (!/^\d{1,7}$/.test(digits)) return undefined;
  const rand = Number(digits);
  if (rand > 1_000_000) return undefined;
  return rand === 0 ? null : rand;
}
