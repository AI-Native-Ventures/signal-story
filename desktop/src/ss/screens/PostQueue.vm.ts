// admin/PostQueue: the posts to put up on one day, in time order. Plain data. Times are Africa/Johannesburg ("09:00").

export type QueueWhere = "both" | "facebook" | "instagram";

/** Whether Signal Story holds the client's page access. A missing one names the page it lacks. */
export type QueueAccess =
  | { ok: true }
  | { ok: false; missing: "Facebook" | "Instagram" };

export type QueueRowVm = {
  id: string;
  /** "09:00". */
  time: string;
  client: string;
  /** Two letters in the client's tile. */
  initials: string;
  /** The post's line. */
  post: string;
  where: QueueWhere;
  access: QueueAccess;
  /** posted: it went out, at `postedAt`. due: it has not been marked posted yet. */
  state: "posted" | "due";
  /** "09:02". Set when `state` is posted. */
  postedAt?: string;
};

export type PostQueueVm = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** The day on screen, worded by the server: "Today, 8 December". */
  dayLabel: string;
  toPostToday: number;
  posted: number;
  late: number;
  clientsWePostFor: number;
  /**
   * Phase 6 is installed: a due row has a "Post" button (the browser agent posts it). Without it the row has "Mark as
   * posted", which always works by hand.
   */
  browserPosting: boolean;
  rows: QueueRowVm[];
};

/** How many rows still wait to be posted. */
export function dueCount(rows: readonly QueueRowVm[]): number {
  return rows.filter((row) => row.state === "due").length;
}

/** What a row's button does. */
export function queueAction(
  row: Pick<QueueRowVm, "state">,
  browserPosting: boolean,
): "open" | "post" | "mark_posted" {
  if (row.state === "posted") return "open";
  return browserPosting ? "post" : "mark_posted";
}
