/** The three filters over the log, in the order the board draws them. */
export type ActivityFilterKind = "who" | "what" | "when";

export type ActivityFilter = {
  /** The `id` of the choice that is on. */
  value: string;
  options: { id: string; label: string }[];
};

/** One line of the log, already worded: "Today 09:41", "Thabo M.", "Sent the link to start", "Corner Bakery". */
export type ActivityLogRow = {
  id: string;
  when: string;
  who: string;
  did: string;
  on: string;
};

/**
 * The Activity log's view model. Everything is already worded for display by the page that loads it
 * (`ss/settings/ActivityLogPage.tsx`): the relay's lines, the people's names and the times in Johannesburg.
 */
export type ActivityLogVm = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  filters: Record<ActivityFilterKind, ActivityFilter>;
  rows: ActivityLogRow[];
  /** Where this page sits. `total` is left out when the relay does not count (it never does for a log this long). */
  range: { from: number; to: number; total?: number };
  hasPrevious: boolean;
  hasNext: boolean;
  /** A page is being fetched. */
  loading?: boolean;
};
