/** Where a friend you told has got to. */
export type FriendStatus = "earned" | "preview_ready" | "opened";

export type ReferFriend = {
  /** Stable id of the friend. Two friends can share a business name, so rows key by this, never by name. */
  id: string;
  /** The friend's business name. */
  name: string;
  status: FriendStatus;
  /** What the owner earned from this friend, in cents. Only read for "earned". */
  earnedCents: number;
};

/** The Tell a friend screen's view model. Amounts are whole cents, worked out by the server. */
export type ReferVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  /** The owner's own link, as shown (no scheme), for example "signalstory.co.za/r/kasicoals". */
  link: string;
  friends: readonly ReferFriend[];
  /** Everything earned so far, in cents. It comes off the next payment. */
  earnedCents: number;
  /** The link was just copied: the Copy button says so. */
  copied?: boolean;
};
