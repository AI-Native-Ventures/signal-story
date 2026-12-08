import type { CommunityUnreadState } from "@/features/communities/useCommunityUnread";
import type { Community } from "@/features/communities/types";

/** Appended to an accessible name when another workspace has unread. */
export const OTHER_WORKSPACES_UNREAD_LABEL = "other workspaces have unread";

/**
 * Whether a workspace shows an unread dot. Same meaning as the community
 * rail's dot: only a workspace that was actually observed with unread
 * activity. Not yet observed, loading and failed observations never show one.
 */
export function workspaceHasUnreadDot(
  unread: CommunityUnreadState | undefined,
): boolean {
  return unread?.state === "ready" && unread.hasUnread;
}

/**
 * The ids of the OTHER workspaces that have unread activity. The workspace
 * you are in is never included: its unread state is the app's own.
 */
export function otherUnreadWorkspaceIds(
  workspaces: readonly Community[],
  activeWorkspaceId: string | null,
  unreadByCommunity: Record<string, CommunityUnreadState>,
): ReadonlySet<string> {
  const ids = new Set<string>();
  for (const workspace of workspaces) {
    if (workspace.id === activeWorkspaceId) continue;
    if (workspaceHasUnreadDot(unreadByCommunity[workspace.id])) {
      ids.add(workspace.id);
    }
  }
  return ids;
}
