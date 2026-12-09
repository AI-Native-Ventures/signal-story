import { Menu } from "lucide-react";

import type { Community } from "@/features/communities/types";
import { WorkspaceMark } from "@/features/communities/ui/WorkspaceMark";
import { useSidebar } from "@/shared/ui/sidebar";

type MobileNavigationHeaderProps = {
  activeWorkspace: Community | null;
};

/**
 * The top bar of a narrow window: the business name and the button that
 * opens the navigation drawer, which is the sidebar's only handle there.
 */
export function MobileNavigationHeader({
  activeWorkspace,
}: MobileNavigationHeaderProps) {
  const sidebar = useSidebar();
  const workspaceName = activeWorkspace?.name ?? "No workspace";
  const initial = workspaceName.trim().slice(0, 1).toUpperCase() || "C";

  return (
    <div
      className="flex shrink-0 items-center gap-2 px-4 pb-1 pt-12"
      data-testid="mobile-workspace-header"
    >
      <div className="flex min-h-10 min-w-0 flex-1 items-center gap-2.5">
        <WorkspaceMark
          className="grid h-9 w-9 shrink-0 place-items-center overflow-hidden rounded-xl bg-sidebar text-sm font-bold text-sidebar-foreground"
          communityIconFit="cover"
          communityId={activeWorkspace?.id}
          dataTestId="mobile-workspace-mark"
          fallbackContent={<span>{initial}</span>}
          imageFit="contain"
          name={workspaceName}
          relayUrl={activeWorkspace?.relayUrl}
        />
        <span
          className="truncate text-base font-semibold"
          data-testid="mobile-workspace-name"
        >
          {workspaceName}
        </span>
      </div>
      <button
        aria-label="Open navigation"
        className="grid h-10 w-10 shrink-0 place-items-center rounded-xl text-muted-foreground outline-hidden hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
        data-testid="mobile-open-navigation"
        onClick={sidebar.toggleSidebar}
        type="button"
      >
        <Menu aria-hidden="true" className="h-5 w-5" />
      </button>
    </div>
  );
}
