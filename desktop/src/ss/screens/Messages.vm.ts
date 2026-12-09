/** The four lists of the Messages screen, left to right. */
export type MessagesTabKey =
  | "needsYou"
  | "agentsAnswering"
  | "withEntrepreneurs"
  | "quiet";

/** One chat in the list. `time` is already written in Africa/Johannesburg ("09:38", "Yesterday", "Monday"). */
export type ConversationVm = {
  id: string;
  /** The business. */
  name: string;
  time: string;
  /** Draws the accent dot beside the time. */
  unread: boolean;
  /** The last message, one line. */
  preview: string;
  /** The first name and initial of the person who owns the chat ("Thabo M."). */
  owner: string;
};

/** A message in the thread. `sender` is the name over the text ("Messenger", "Ma Dlamini"); `from` picks the side. */
export type BubbleRow = {
  kind: "bubble";
  from: "me" | "them";
  sender: string;
  text: string;
};

/** The line the WhatsApp notice leaves between messages: it was opened after N minutes, or not for N days. */
export type NoticeRow = {
  kind: "notice";
  outcome:
    | { state: "opened"; afterMinutes: number }
    | { state: "notOpened"; forDays: number };
};

export type ThreadRow = BubbleRow | NoticeRow;

/** The messages of one day. `day` is the label ("4 December", "Today"); `channel` says where they were sent. */
export type ThreadGroup = {
  day: string;
  channel: "whatsapp" | "app";
  rows: ThreadRow[];
};

/** What every viewer of a thread may see. It has no phone number of anyone: see EntrepreneurThreadVm. */
export type ThreadCore = {
  id: string;
  /** The business. */
  name: string;
  /** The stage label of the lead ("Preview sent"), worded by the pipeline. */
  stageLabel: string;
  groups: ThreadGroup[];
};

/** The facts in the "This chat" card. */
export type ChatFacts = {
  /** Who owns the chat. */
  with: string;
  campaign: string;
  /** The day the owner said yes to WhatsApp notices. */
  saidYesOn: string;
  noticesToday: { sent: number; cap: number };
  /** The time the owner last opened the app. */
  lastOpenedApp: string;
};

/**
 * The thread an entrepreneur sees. It is a separate type on purpose: the owner's phone number must never reach an
 * entrepreneur, so this type has no `ownerNumber`, anywhere (Messages.vm.check.ts fails the typecheck if it gains one).
 */
export type EntrepreneurThreadVm = ThreadCore;

/** The thread an admin sees: the shared thread, the chat facts, and the owner's number (never drawn on this screen). */
export type ThreadVm = ThreadCore & {
  facts: ChatFacts;
  ownerNumber: string;
  /**
   * The state of THIS chat's reply box. It belongs to the chat, so a refusal for chat A is never drawn under chat B:
   * the parent keeps one `ReplyVm` per chat and hands the open chat its own. The parent sets a chat's reply back to
   * `open` when a reply to it is accepted (a `refused` message does not clear itself).
   */
  reply: ReplyVm;
};

/**
 * Whether the admin can reply now. `open`: the box works. `closed`: the owner last wrote more than 24 hours ago, so
 * WhatsApp allows no free-form reply: the box and Send are off and a notice says why. `refused`: the server turned the
 * last reply down; `message` is the server's own words and is shown under the box, with the typed text kept.
 */
export type ReplyVm =
  | { state: "open" }
  | { state: "closed" }
  | { state: "refused"; message: string };

export type MessagesVm = {
  /** The red count on the "Needs a person" nav item. */
  needsAPerson: number;
  tab: MessagesTabKey;
  /** How many chats each tab holds. */
  tabs: Record<MessagesTabKey, number>;
  conversations: ConversationVm[];
  /** The open chat, if one is open. Its `id` is the selected row of the list. */
  thread?: ThreadVm;
  /** "Take over" shows only when the admin may take the chat from its agent. */
  canTakeOver: boolean;
  /** The "WhatsApp notices" card. */
  notices: {
    sentToday: number;
    openedWithinHourPercent: number;
    askedToStop: number;
  };
};
