import {
  type ConnDetailStatus,
  type ConnPage,
  type ConnectionRowLike,
  connDetailStatus,
  detailText,
} from "./ConnDetail.vm.ts";

/** Where an address is: live, pointing at the website, or waiting for the owner. */
export type AddressState =
  | "live"
  | "pointing"
  | "owner_must_change"
  | "waiting_for_login";

/** The secure padlock on an address. */
export type PadlockState = "on" | "being_issued" | "waiting";

/** The one button on an address row. */
export type AddressAction = "open" | "help" | "nudge";

export type CloudflareAddress = {
  id: string;
  address: string;
  state: AddressState;
  /** How long a pointing address has left, in hours (the badge says "Pointing, about 1 hour left"). */
  hoursLeft?: number;
  padlock: PadlockState;
  action: AddressAction;
};

/**
 * Settings, Connections, Cloudflare. The website and address figures arrive once websites exist (a later phase); until then
 * the page shows the zone and how the account is doing.
 */
export type ConnCloudflareVm = {
  needsCount?: number;
  status: ConnDetailStatus;
  errorCode?: string;
  /** The zone the websites' addresses live in. */
  zone?: string;
  hosted?: { total: number; live: number; previews: number };
  addressCount?: number;
  /** Addresses where the owner has to do something. */
  waitingForOwner?: number;
  certificatesExpiring?: number;
  addresses?: ConnPage & { rows: CloudflareAddress[] };
};

/** The page's view model from the connection's row. */
export function connCloudflareVmFromRow(
  row: ConnectionRowLike,
  needsCount?: number,
): ConnCloudflareVm {
  const zone = detailText(row.detail, "zone");
  return {
    ...(needsCount ? { needsCount } : {}),
    status: connDetailStatus(row.status),
    ...(row.lastErrorCode ? { errorCode: row.lastErrorCode } : {}),
    ...(zone ? { zone } : {}),
  };
}
