/** What the owner wants changed. The server stores these four names (Task P4-T28). */
export type ChangeTopic =
  | "wording_prices"
  | "photos"
  | "hours_contact"
  | "other";

/** The four topics in the order the screen draws them. */
export const CHANGE_TOPICS: readonly ChangeTopic[] = [
  "wording_prices",
  "photos",
  "hours_contact",
  "other",
];

/** What the owner sends: the topic, their words, and the post when they came from Fix this on a post (plan gap G4). */
export type ChangeSend = { topic: ChangeTopic; body: string; postId?: string };

/** client/Change: Ask for a change. */
export type ChangeVm = {
  /** The business name, the grey name in the top bar. */
  business: string;
  /** The card that is chosen to begin with. The screen follows it: a new value here changes the chosen card. Null: none chosen. */
  topic: ChangeTopic | null;
  /** The words typed to begin with. The screen follows it the same way. Empty to begin with. */
  body: string;
  /** The post this change is about (Fix this on a post opens this screen with `/change?post=<id>`), or null. */
  postId: string | null;
  /** True while a send is on its way: Send shows its busy look and ignores taps. */
  sending: boolean;
  /** True when the last send failed: a message says so and Send can be tapped again. */
  sendFailed: boolean;
  /** Where the back arrow goes (Home). */
  backHref: string;
};

/** Whether Send can act: a topic is chosen and there are words. */
export function canSendChange(
  topic: ChangeTopic | null,
  body: string,
): boolean {
  return topic !== null && body.trim() !== "";
}
