/** Why the owner says no. The server stores these four words with the stop. */
export type NotForMeReason =
  | "has_website"
  | "too_expensive"
  | "not_now"
  | "other";

/** What Send hands over. The reason is left out when the owner picked none: telling us why is optional. */
export type NotForMeRequest = { reason?: NotForMeReason };

/**
 * The NotForMe screen's view model: the owner says the preview is not for them, and we stop the messages. There is no tab
 * bar here, the owner has no account yet. The screen keeps the reason the owner picks until the view model changes under it.
 * A view model with the same values as before keeps what the owner did; to start over the host mounts the screen again (a new React key).
 */
export type NotForMeVm = {
  /** The business the preview is for, the grey name in the top bar. */
  businessName: string;
  /** Where the back arrow and Go back to my website go (the preview the owner came from). */
  backHref: string;
  /** The reason that is picked when the screen opens. Null when none is. */
  reason: NotForMeReason | null;
  /** True while the request is being sent: Send shows its busy look and cannot be pressed again. */
  sending: boolean;
};
