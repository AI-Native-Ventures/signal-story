/**
 * The owner chat (`/chat/{businessId}`), in its two flavours: a lead she has not paid yet, and a client the
 * entrepreneur looks after. The server sends the newest 30 items (GET /api/ss/team/chats/{businessId}); older pages
 * come by the `before` keyset cursor and are merged in front without reordering. Message bodies arrive as the server
 * already filtered them (a number in one is "[number hidden]"): the screen renders a body exactly as sent and never
 * builds a number, a tel: link or anything else out of it.
 */
export type ChatMessageVm = {
  kind: "message";
  /** The message, for example "m-1". The keyset cursor is one of these. */
  id: string;
  /** "me" is the signed-in entrepreneur (right), "them" is the owner (left). */
  from: "me" | "them";
  /** What was said, as the server sends it (already filtered). Shown as it is. */
  body: string;
  /** When it was sent, ISO with the +02:00 offset. Shown as the Johannesburg clock, "09:12". */
  at: string;
};

/** A system line between messages, for example that WhatsApp told her she has a message. Server words, shown as sent. */
export type ChatNoticeVm = {
  kind: "notice";
  id: string;
  text: string;
};

export type ChatItemVm = ChatMessageVm | ChatNoticeVm;

/** The quick actions the server takes (POST /api/ss/team/chats/{businessId}/quick { kind }). */
export type QuickKind = "send_link" | "ask_photos" | "pass" | "offer_more";

/**
 * entrepreneur/ChatLead and entrepreneur/ChatClient (`/chat/{businessId}`): the thread with one owner, oldest first
 * on screen, and where the bars and pills go. The lead flavour carries the send-the-link and ask-for-photos pills;
 * the client flavour carries pass-to-Signal-Story and offer-her-more.
 */
export type ChatVm = {
  /** The business the thread is with, for example "b-17". A different business starts the composer over. */
  businessId: string;
  /** Where the back arrow goes (the brief for a lead, the clients for a client). */
  backHref: string;
  /** Where the phone icon in the top bar goes (the page with the Call button for that business). */
  callHref: string;
  /** The owner's name as the server sends it, for example "Ma Dlamini" or "Nomsa". The top bar title and the placeholder. */
  ownerName: string;
  /** The business, for example "Corner Bakery". The grey line under the name. */
  business: string;
  /** The time now, ISO with the +02:00 offset. It names the day pills ("Today" on its Johannesburg day). */
  now: string;
  /** The thread, oldest first: messages and the notices between them. */
  items: ChatItemVm[];
  /** What the composer starts with (a draft the wiring kept). Empty on the boards. */
  draft: string;
  /** True while the server holds items older than the oldest on screen: "Show older messages" is drawn. */
  hasOlder: boolean;
  /** Where "Offer her more" goes (client flavour, `/clients/{businessId}/offer`). Null on a lead. */
  offerHref: string | null;
};

/**
 * Put an older page in front of what is on screen: the older items first, in their order, then the current ones in
 * theirs. An id already on screen (or twice in the older page) is drawn once, where it first appears, so an overlap
 * between pages never reorders or duplicates a row.
 */
export function mergeOlderPage(
  current: readonly ChatItemVm[],
  older: readonly ChatItemVm[],
): ChatItemVm[] {
  const seen = new Set(current.map((item) => item.id));
  const front: ChatItemVm[] = [];
  for (const item of older) {
    if (seen.has(item.id)) continue;
    seen.add(item.id);
    front.push(item);
  }
  return [...front, ...current];
}

/** The `before` cursor for the next older page: the oldest message on screen. Null when there is none. */
export function beforeCursor(items: readonly ChatItemVm[]): string | null {
  for (const item of items) {
    if (item.kind === "message") return item.id;
  }
  return null;
}
