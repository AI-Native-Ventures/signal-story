/**
 * The view models of the three "Talk to us" screens (client/CallBack, client/CallDone, client/ChatPerson). They share
 * one chat list: the same thread, the same composer, the same way back. What differs is who is on the other end (the
 * assistant, the assistant after it passed the question on, a person) and the buttons under the thread.
 */

/** Who wrote a message. `me` is the owner, `agent` the Signal Story assistant, `them` a person at Signal Story. */
export type ChatFrom = "me" | "them" | "agent";

export type ChatMessage = {
  /** Stable for the life of the thread. Keys the list and tells the screen which message is the newest. */
  id: string;
  from: ChatFrom;
  /** The words as written. Shown as text, never as markup. */
  text: string;
};

/** The quick questions the assistant offers. The words are the screen's copy, so the view model only names them. */
export type QuickKey = "photos" | "pay" | "cancel" | "person";

/** What every Talk to us screen shows: the way back, the business name in the top bar, the thread in order. */
export type ChatVm = {
  /** The business the chat is for, the grey name in the top bar. */
  businessName: string;
  /** Where the back arrow goes (the website preview the owner came from). */
  backHref: string;
  /** Oldest first. The screen keeps the newest in view and announces it once. */
  messages: ChatMessage[];
};

/** client/CallBack: the assistant answers, and offers quick questions under the thread. */
export type CallBackVm = ChatVm & {
  /** The questions still on offer, in the order drawn. A question already asked is left out. */
  quick: QuickKey[];
};
