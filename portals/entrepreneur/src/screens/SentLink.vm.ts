/**
 * entrepreneur/SentLink (`/calls/{id}/result/sent`): the start link went to the owner, and what happens next. The message is
 * the one the server sent in her Signal Story chat, shown as it went (a number in it was already hidden by the server).
 */
export type SentLinkVm = {
  /** The business the link went to. The resend posts to its chat: POST /api/ss/team/chats/{businessId}/quick. */
  businessId: string;
  /** Where the back arrow goes (the result page). */
  backHref: string;
  /** The signed-in person's initials, for the account link in the top bar. */
  initials: string;
  /** Alerts nobody has opened. Above 0 the bell has the orange dot. */
  unread: number;
  /** The owner's first name as the server sends it, for example "Ma Dlamini". */
  ownerName: string;
  /** When the link was sent, ISO with the +02:00 offset. Shown as the clock time, "09:40". */
  sentAt: string;
  /** What was sent: the text, then the link's own words in bold ("Start my plan"). */
  message: { text: string; linkLabel: string };
  /** What the entrepreneur earns each month once she pays, in whole cents (5000 is R50). */
  earnCents: number;
  /** Where "Back to my calls" goes. */
  callsHref: string;
};
