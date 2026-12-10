import type { AddOnId } from "./keeping.ts";

// The view model of Setup, Add-ons (admin/Setups): three figures and the add-ons being set up for clients.

/** What stands between the client and a working add-on. */
export type AddOnStep =
  | "instagramMissing"
  | "waitingMenu"
  | "claimingGoogle"
  | "introduced";

/** Who has the next move: the client, or a named agent or person ("Success", "Thabo M."). */
export type AddOnWithVm = { kind: "client" } | { kind: "named"; name: string };

/** The row's one button. */
export type AddOnAction = "open" | "nudge";

type AddOnRowCommon = {
  id: string;
  /** Two letters in the square avatar. */
  initials: string;
  business: string;
  addOn: AddOnId;
  with: AddOnWithVm;
  /** How long, or since when, written by the server: "2 days", "5 Dec". */
  since: string;
  action: AddOnAction;
};

export type AddOnRowVm = AddOnRowCommon &
  (
    | { step: Exclude<AddOnStep, "introduced"> }
    /** The person who introduced the client is named in the step: "Thabo M. introduced". */
    | { step: "introduced"; introducedBy: string }
  );

export type AddOnsVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  tiles: {
    beingSetUp: number;
    waitingForClient: number;
    running: number;
  };
  rows: AddOnRowVm[];
};
