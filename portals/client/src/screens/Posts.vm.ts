import type { PreviewLinks } from "./Preview.vm.ts";

/** One post in the first week: its picture and the few words that name it. */
export type PostVm = {
  /** Stable id, the list key. */
  id: string;
  /** What the post is about ("The coals are on"). Says what the picture shows, for a screen reader. */
  title: string;
  /** The post's picture, as an address the browser can load. */
  pictureUrl: string;
};

/**
 * The Posts screen's view model: the second tab of the preview. The posts are made for the owner before they pay, and
 * they are free with either plan.
 */
export type PostsVm = {
  /** The business the posts were made for, the grey name in the top bar. */
  businessName: string;
  /** The cheapest plan per month as shown, for example "R500". */
  fromPrice: string;
  /** The posts, in the order they go out. Empty while they are still being made. */
  posts: readonly PostVm[];
  links: PreviewLinks;
};
