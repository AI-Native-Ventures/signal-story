import { OTHER_WORKSPACES_UNREAD_LABEL } from "@/features/communities/workspaceUnread";
import type { Community } from "@/features/communities/types";
import { WorkspaceMark } from "@/features/communities/ui/WorkspaceMark";
import { WorkspaceSwitcherMenu } from "@/features/communities/ui/WorkspaceSwitcherMenu";

type MapWorkspaceSwitcherProps = {
  activeWorkspace: Community | null;
  workspaces: Community[];
  /** The other workspaces with unread; observed once, in the map shell. */
  unreadWorkspaceIds: ReadonlySet<string>;
  onCopyWorkspaceLink: () => void;
  onCreateWorkspace: () => void;
  onInvitePeople: () => void;
  onJoinWorkspace: () => void;
  onOpenWorkspaceSettings: () => void;
  onSwitchWorkspace: (id: string) => void;
};

/**
 * The workspace switcher in the map top bar. It shows a dot on another
 * workspace's row, and on its own button when any other workspace has unread.
 * The observation itself lives in the map shell (one poll loop on every
 * screen), so this only renders what it is given.
 */
export function MapWorkspaceSwitcher({
  activeWorkspace,
  workspaces,
  unreadWorkspaceIds: unreadIds,
  ...handlers
}: MapWorkspaceSwitcherProps) {
  const workspaceName = activeWorkspace?.name ?? "No workspace";
  const workspaceInitial =
    workspaceName.trim().slice(0, 1).toUpperCase() || "C";
  const otherHasUnread = unreadIds.size > 0;

  return (
    <WorkspaceSwitcherMenu
      activeWorkspace={activeWorkspace}
      {...handlers}
      renderTrigger={({ open }) => (
        <button
          aria-expanded={open}
          aria-haspopup="dialog"
          aria-label={`Switch workspace, current workspace ${workspaceName}${otherHasUnread ? `, ${OTHER_WORKSPACES_UNREAD_LABEL}` : ""}`}
          className="map-shell-company-trigger"
          data-testid="map-shell-company"
          type="button"
        >
          <WorkspaceMark
            className="map-shell-company-mark"
            communityIconFit="contain"
            communityId={activeWorkspace?.id}
            dataTestId="map-shell-company-mark"
            fallbackContent={<span>{workspaceInitial}</span>}
            imageFit="contain"
            name={workspaceName}
            relayUrl={activeWorkspace?.relayUrl}
          />
          <span className="map-shell-company-name">{workspaceName}</span>
          {otherHasUnread ? (
            <span
              className="map-shell-unread-dot map-shell-unread-dot-trigger"
              data-testid="map-shell-company-unread-dot"
            />
          ) : null}
        </button>
      )}
      renderWorkspaceMark={(workspace) => (
        <WorkspaceMark
          className="map-shell-workspace-choice-mark"
          communityIconFit="contain"
          communityId={workspace.id}
          fallbackContent={
            <span>
              {workspace.name.trim().slice(0, 1).toUpperCase() || "C"}
            </span>
          }
          imageFit="contain"
          name={workspace.name}
          relayUrl={workspace.relayUrl}
        />
      )}
      unreadWorkspaceIds={unreadIds}
      workspaces={workspaces}
    />
  );
}
