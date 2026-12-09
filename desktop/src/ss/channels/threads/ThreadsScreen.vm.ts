// The view model for admin/Threads ("Threads waiting for you"): three tabs with counts and the rows of the open tab.
// Plain data only (ui-refs/fixtures/admin/Threads.json is this object).

export type ThreadsTab = "waiting" | "following" | "done";

/** What a row asks of you: approve it, take a call, or just open it. */
export type ThreadAction = "approve" | "call" | "open_only";

/** The agent that wrote the last message. A proper name, so it comes from the data. */
export type ThreadFrom = {
  slug:
    | "scout"
    | "designer"
    | "support"
    | "messenger"
    | "publisher"
    | "bookkeeper"
    | "success";
  name: string;
};

export type ThreadRow = {
  id: string;
  title: string;
  channelSlug: string;
  from: ThreadFrom;
  lastText: string;
  action: ThreadAction;
  /** An approve row where the agent also offers a look first ("Approve or look"). */
  lookFirst?: boolean;
};

/** Where the next page of rows starts. Opaque to the screen: it hands it back to `onMore`. */
export type Cursor = string;

export type ThreadsVm = {
  /** The red count on the "Needs a person" row of the admin nav. */
  needsCount: number;
  tab: ThreadsTab;
  counts: { waiting: number; following: number; doneToday: number };
  rows: ThreadRow[];
  next?: Cursor;
};

/**
 * What a row offers, in the order a person meets it. A row that waits for approval offers "Approve" and "Open"; the board
 * draws the approval as a red chip beside the Open button, so Open is the one control on the row. "Needs a call" is a chip
 * too, and a row that only opens offers just "Open".
 */
export function buttonsFor(row: Pick<ThreadRow, "action">): string[] {
  return row.action === "approve" ? ["Approve", "Open"] : ["Open"];
}
