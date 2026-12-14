/** What the owner says about their website address. The server stores these four words. */
export type DomainChoice = "has_login" | "no_login" | "need_one" | "not_sure";

/** What Continue hands over. The address is only there for the first two choices, trimmed. */
export type DomainRequest = {
  choice: DomainChoice;
  address: string | null;
};

/**
 * The Domain screen's view model: the owner says whether they already have a website address. The screen keeps what the
 * owner picks and types until the view model changes under it; a new `choice` or `address` here replaces it.
 * A view model with the same values as before keeps what the owner did; to start over the host mounts the screen again (a new React key).
 */
export type DomainVm = {
  /** The business the address is for, the grey name in the top bar. */
  businessName: string;
  /** Where the back arrow goes (the Paid screen). */
  backHref: string;
  /** What a new address costs a year as shown, in the note under the choices. */
  price: string;
  /** The card that is picked when the screen opens. Null when the owner has not picked one. */
  choice: DomainChoice | null;
  /**
   * The address typed so far. Null means the address has not been asked for yet: the field appears when the owner picks one
   * of the first two choices. A host that wants the field open from the start sends a string (an empty one is fine).
   */
  address: string | null;
  /** True while the answer is being sent: Continue shows its busy look and cannot be pressed again. */
  continuing: boolean;
};
