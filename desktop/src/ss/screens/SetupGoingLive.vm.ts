// The view model of Setup, Going live (admin/Setup): four figures, the three filter chips and the clients paid but not yet live.
// The screen draws what the model holds; the rule that puts a client in "To do" is the server's.

/** The filter chips, in the order the board draws them. */
export type GoingLiveTab = "todo" | "live" | "renewals";

export const GOING_LIVE_TABS: readonly GoingLiveTab[] = [
  "todo",
  "live",
  "renewals",
];

/** Where the client's website address comes from. */
export type AddressSource = "newBuy" | "hasOneHe" | "hasOneThey";

/** What is happening to the address now. */
export type GoingLiveStep =
  | "buyingAddress"
  | "pointing"
  | "checksBeforeLive"
  | "cannotLogIn"
  | "waitingForLogin";

/** The row's one button: open the client, nudge them, or help them. */
export type GoingLiveAction = "open" | "nudge" | "help";

export type GoingLiveRowVm = {
  id: string;
  /** Two letters in the square avatar. */
  initials: string;
  business: string;
  /** "jabustyres.co.za". */
  address: string;
  source: AddressSource;
  step: GoingLiveStep;
  /** How long it has been this way, written by the server: "Paid today", "3 days". */
  since: string;
  action: GoingLiveAction;
};

export type GoingLiveVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  tiles: {
    /** Clients paid but not live yet. */
    goingLive: number;
    addressesToConnect: number;
    /** The clients that are stuck, and the longest-stuck one named with how long (seconds). */
    stuck: { count: number; business?: string; ageSeconds?: number };
    renewalsIn30Days: number;
  };
  /** The chip that is on. */
  tab: GoingLiveTab;
  counts: Record<GoingLiveTab, number>;
  rows: GoingLiveRowVm[];
};
