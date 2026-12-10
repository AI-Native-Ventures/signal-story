// admin/Posts: every post Signal Story makes for clients, in four tabs. Plain data. Times are Africa/Johannesburg, already
// formatted by the server ("12:00").

export type PostsTab = "to_post" | "waiting_for_ok" | "posted" | "clients_post";
export const POSTS_TABS: readonly PostsTab[] = [
  "to_post",
  "waiting_for_ok",
  "posted",
  "clients_post",
];

export type PostStatus =
  | "due_now"
  | "later_today"
  | "client_said_ok"
  | "waiting_for_ok"
  | "posted"
  | "clients_post";

export type PostPlace = "facebook" | "instagram";

/** When a post goes out: today or tomorrow by name, or a weekday ("Friday"). */
export type PostGoesOut = {
  day: "today" | "tomorrow" | { name: string };
  time: string;
};

export type PostRowVm = {
  id: string;
  client: string;
  /** The post's title: "Before and after". */
  title: string;
  /** The line under the title. */
  line: string;
  goesOut: PostGoesOut;
  where: PostPlace[];
  status: PostStatus;
};

export type PostsVm = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  madeThisWeek: number;
  forUsToPost: number;
  postedSoFar: number;
  waitingForOk: number;
  tab: PostsTab;
  tabCounts: Record<PostsTab, number>;
  rows: PostRowVm[];
  /** The keyset page on screen: "1 to 6 of 6". */
  range: { from: number; to: number; total: number };
  hasPrevious: boolean;
  hasNext: boolean;
};

/** What a row's button does: a post Signal Story must put up is marked as posted by hand, any other is only opened. */
export function rowAction(status: PostStatus): "mark_posted" | "open" {
  return status === "due_now" || status === "later_today"
    ? "mark_posted"
    : "open";
}
