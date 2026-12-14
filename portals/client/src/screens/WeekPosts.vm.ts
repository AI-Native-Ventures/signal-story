/** The days of the week, as the server names them. The screen turns each into a word through the locale file. */
export type PostDay =
  | "monday"
  | "tuesday"
  | "wednesday"
  | "thursday"
  | "friday"
  | "saturday"
  | "sunday";

/** One post of a week. */
export type WeekPost = {
  id: string;
  /** The day it is posted (this week) or was posted (an older week). */
  day: PostDay;
  /** The post's text, as the owner copies it. */
  text: string;
  /** The picture, as a web address. */
  imageUrl: string;
  /** What the picture shows, for a screen reader. */
  imageAlt: string;
};

/**
 * One week of posts (client/WeekPosts is this week, client/LastWeek an older one: one screen, `thisWeek` tells them apart).
 * The week's name comes from the server (post_week_label, Task P4-T01): the screen never works out a week number.
 */
export type WeekPostsVm = {
  /** The business name, the grey name in the top bar. */
  business: string;
  /** The week as the server names it, for example "December, week 2". */
  label: string;
  /** True for the week now: the days read "Post on Monday". An older week reads "Monday". */
  thisWeek: boolean;
  /** The older week's page. Null when there is none: the arrow is dim and does nothing. */
  olderHref: string | null;
  /** The newer week's page. Null when this is the newest. */
  newerHref: string | null;
  /** The month list ("All months"). */
  allMonthsHref: string;
  posts: WeekPost[];
  /** "Too busy? We post for you for R500 a month": the monthly price in whole cents. Null hides the line (we post for them already). */
  wePostCents: number | null;
};
