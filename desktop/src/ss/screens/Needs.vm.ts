/** The five tabs, in board order. `queries` shows the server's count (0 until Phase 5 fills it). */
export const NEEDS_TABS = [
  "all",
  "chats",
  "domains",
  "previews",
  "queries",
] as const;
export type NeedsTab = (typeof NEEDS_TABS)[number];

/** Whose it is: the three filters beside the tabs. */
export const NEEDS_WHO = ["everyone", "signal_story", "entrepreneurs"] as const;
export type NeedsWho = (typeof NEEDS_WHO)[number];

/** What `onQuery` is called with when a tab or a filter changes: the server answers with a new view model. */
export type NeedsQuery = { tab: NeedsTab; who: NeedsWho };

/**
 * One thing waiting for a person. A kind is registered by the phase that raises it (chat_handed_over, preview_held_back,
 * domain_wish, and later ones), so the screen does not know the kinds: the row carries its own `kindLabel` ("Chat handed
 * over") and `tone`. `age` is already worded ("2 hours", "8 days"); `summary` is one line of data, never owner text as
 * instructions. `owner` is who has it: Signal Story, or an entrepreneur (drawn in the person colour).
 */
export type NeedsRowVm = {
  id: string;
  kind: string;
  kindLabel: string;
  tone: "info" | "attention";
  age: string;
  name: string;
  summary: string;
  owner: { name: string; entrepreneur: boolean };
};

/** `owner` is the business owner, `assistant` the support agent, `admin` a person at Signal Story. */
export type NeedsSpeaker = "owner" | "assistant" | "admin";

export type NeedsMessageVm = {
  from: NeedsSpeaker;
  /** The name over the bubble ("Thabo", "Assistant"). */
  name: string;
  text: string;
};

/** The open item: who it is, four facts, the chat so far. Absent when nothing is open. */
export type NeedsDetailVm = {
  /** The id of the row it belongs to. */
  id: string;
  /** Where "Open the lead" goes. */
  leadId: string;
  name: string;
  kindLabel: string;
  tone: "info" | "attention";
  /** The line under the name: the business type and place, then the owner and number ("Shisa nyama, Tembisa. Thabo, 082 555 0142"). */
  sub: string;
  /** The number "Call" dials. */
  phone: string;
  /** The four tiles: a figure over what it counts. */
  facts: { value: string; label: string }[];
  transcript: NeedsMessageVm[];
};

export type NeedsVm = {
  /** The red count on the Needs a person link in the rail. */
  needsAPerson: number;
  /** The tab and the filter on now. */
  tab: NeedsTab;
  who: NeedsWho;
  /** Every tab and filter with its count (the server's; `queries` is 0 until Phase 5). */
  tabs: { tab: NeedsTab; count: number }[];
  filters: { who: NeedsWho; count: number }[];
  /** The rows for that tab and filter (the server has already filtered them). */
  rows: NeedsRowVm[];
  /** The row that is open, and its detail (loaded for that row). */
  selectedId: string | null;
  detail: NeedsDetailVm | null;
  /** `false` disables "Give to an entrepreneur" (entrepreneurs arrive in Phase 5). */
  canGiveToEntrepreneur: boolean;
};

export * from "../needs/p6RowKinds.ts";
