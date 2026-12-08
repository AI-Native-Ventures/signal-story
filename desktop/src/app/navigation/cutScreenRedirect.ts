import { redirect } from "@tanstack/react-router";

/**
 * Screens the product no longer has. Their routes stay registered so old
 * history entries, bookmarks and links still land somewhere: the map home.
 *
 * The redirect runs in `beforeLoad`, so the old screen never renders and the
 * history entry is replaced (Back does not return to a dead address).
 */
export function redirectToMapHome(): never {
  throw redirect({ replace: true, to: "/" });
}
