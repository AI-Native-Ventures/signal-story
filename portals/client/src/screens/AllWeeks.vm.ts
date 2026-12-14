/**
 * What a week of the month is to the owner:
 * - "this": the week now ("This week. 3 posts"), a link.
 * - "past": a week that is done ("3 posts"), a link.
 * - "next": the next week, not made yet ("Ready on Monday"). Not a link, and its posts are never shown.
 * - "later": the week after that ("Ready the Monday after"). Same.
 */
export type WeekKind = "this" | "past" | "next" | "later";

export type WeekRow = {
  id: string;
  /** The week's number in its month, as the server counts it (post_week_label, Task P4-T01). The screen never counts weeks. */
  number: number;
  kind: WeekKind;
  /** The week's page. Only for "this" and "past"; a week that is not made yet has none. */
  href: string | null;
  /** How many posts the week has. Only read for "this" and "past". */
  postCount: number;
  /** Small pictures of the week's posts, up to three. Only for "this" and "past". */
  thumbs: string[];
};

/** client/AllWeeks: the weeks of one month. */
export type AllWeeksVm = {
  /** The business name, the grey name in the top bar. */
  business: string;
  /** The month as the server names it, for example "December 2026". */
  monthLabel: string;
  /** The month before. Null when there is none: the arrow is dim and does nothing. */
  olderHref: string | null;
  /** The month after. Null when this is the newest month. */
  newerHref: string | null;
  /** The month picker ("Pick a month"). */
  monthsHref: string;
  /** Where the back arrow goes: the week the owner came from. */
  backHref: string;
  /** In the order they are drawn. */
  weeks: WeekRow[];
};
