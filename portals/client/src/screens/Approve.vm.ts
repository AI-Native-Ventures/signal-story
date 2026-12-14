import type { PostDay } from "./WeekPosts.vm.ts";

/** One post waiting for the owner's answer. */
export type ApprovePost = {
  id: string;
  /** The day it goes out. */
  day: PostDay;
  /** The time it goes out, 24 hour, Africa/Johannesburg, for example "10:00". */
  time: string;
  /** The post's text. */
  text: string;
  /** The picture, as a web address. */
  imageUrl: string;
  /** What the picture shows, for a screen reader. */
  imageAlt: string;
  /** "ok" once the owner said it looks good: the buttons are gone and the row says so. Null while it waits for an answer. */
  answer: "ok" | null;
};

/** client/Approve: this week's posts, each with Looks good and Fix this until the owner answers. */
export type ApproveVm = {
  /** The business name, the grey name in the top bar. */
  business: string;
  /** The week as the server names it, for example "December, week 2". */
  label: string;
  /** The older week's page. Null when there is none: the arrow is dim and does nothing. */
  olderHref: string | null;
  /** The newer week's page. Null when this is the newest. */
  newerHref: string | null;
  /** The month list ("All months"). */
  allMonthsHref: string;
  /** Where the footer line ("Want to OK every post first? Change this") goes: the posting setting. */
  settingsHref: string;
  posts: ApprovePost[];
};

/** Where "Fix this" goes: the Ask for a change screen with the post attached (plan gap G4). */
export function fixHref(postId: string): string {
  return `/change?post=${encodeURIComponent(postId)}`;
}
