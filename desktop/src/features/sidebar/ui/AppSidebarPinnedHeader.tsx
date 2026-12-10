import { ListChecks } from "lucide-react";
import { isMacPlatform } from "@/shared/lib/platform";
import { useIsFullscreen } from "@/shared/lib/useIsFullscreen";
import { TopbarSearch } from "@/features/search/ui/TopbarSearch";
import type { Channel, SearchHit } from "@/shared/api/types";
import type { Community } from "@/features/communities/types";
import {
  SidebarHeader,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
} from "@/shared/ui/sidebar";
import { SidebarMenuLabel } from "@/shared/ui/sidebar-menu-label";
import { useSidebar } from "@/shared/ui/sidebar";
import { needsYouSummaryButtonLabel } from "@/features/cofounder/needsYouSummary";
import {
  ActivityIcon,
  CollapseSidebarIcon,
  ExpandSidebarIcon,
} from "@/shared/ui/colonyIcons";
import { WorkspaceMark } from "@/features/communities/ui/WorkspaceMark";

type SidebarSelectedView =
  | "today"
  | "home"
  | "channel"
  | "messages"
  | "agents"
  | "clients"
  | "work"
  | "business"
  | "team";

type AppSidebarPinnedHeaderProps = {
  activeWorkspace: Community | null;
  channelLabels: Record<string, string>;
  currentChannelId?: string | null;
  currentPubkey?: string;
  onBrowseChannels?: () => void;
  onCreateAgent: () => void;
  onCreateChannel: () => void;
  onOpenDm: (input: { pubkeys: string[] }) => Promise<void>;
  onOpenSearchResult: (hit: SearchHit, query: string) => void;
  onSelectChannel: (channelId: string) => void;
  searchChannels: Channel[];
  searchFocusRequest: number;
  showSidebarCollapseButton: boolean;
  scopeSearchFocusRequest: number;
  suggestionChannels: Channel[];
};

type AppSidebarPrimaryMenuProps = {
  homeBadgeCount: number;
  needsYouCount: number | undefined;
  onSelectNeedsYou: () => void;
  onSelectHome: () => void;
  suppressActivitySelection?: boolean;
  selectedView: SidebarSelectedView;
};

export function AppSidebarPinnedHeader({
  activeWorkspace,
  channelLabels,
  currentChannelId,
  currentPubkey,
  onBrowseChannels,
  onCreateAgent,
  onCreateChannel,
  onOpenDm,
  onOpenSearchResult,
  onSelectChannel,
  searchChannels,
  searchFocusRequest,
  showSidebarCollapseButton,
  scopeSearchFocusRequest,
  suggestionChannels,
}: AppSidebarPinnedHeaderProps) {
  const sidebar = useSidebar();
  const isFullscreen = useIsFullscreen();
  const activeWorkspaceName = activeWorkspace?.name ?? "No workspace";
  const communityInitial =
    activeWorkspaceName.trim().slice(0, 1).toUpperCase() || "C";

  return (
    <div
      className="shrink-0"
      data-testid="sidebar-pinned-header"
      data-mac-chrome={isMacPlatform() && !isFullscreen ? "true" : undefined}
    >
      <div className="colony-sidebar-brand">
        <div className="min-w-0" data-testid="sidebar-business-switcher">
          <WorkspaceMark
            className="colony-sidebar-brand-mark"
            communityIconFit="cover"
            communityId={activeWorkspace?.id}
            dataTestId="sidebar-community-brand-mark"
            dot={<span className="colony-sidebar-brand-dot" />}
            fallbackContent={
              <span data-testid="sidebar-community-brand-fallback">
                {communityInitial}
              </span>
            }
            imageFit="contain"
            name={activeWorkspaceName}
            relayUrl={activeWorkspace?.relayUrl}
          />
          <span className="sidebar-company-name">
            <span title={activeWorkspaceName}>{activeWorkspaceName}</span>
            <span className="sidebar-company-context" title="Company workspace">
              Company workspace
            </span>
          </span>
        </div>
        {showSidebarCollapseButton ? (
          <button
            aria-expanded={sidebar.open}
            aria-label="Toggle Sidebar"
            className="colony-sidebar-collapse"
            data-sidebar="trigger"
            onClick={sidebar.toggleSidebar}
            type="button"
          >
            {sidebar.open ? (
              <CollapseSidebarIcon size={18} />
            ) : (
              <ExpandSidebarIcon size={18} />
            )}
          </button>
        ) : null}
      </div>
      <TopbarSearch
        channelLabels={channelLabels}
        channels={searchChannels}
        currentChannelId={currentChannelId}
        currentPubkey={currentPubkey}
        focusRequest={searchFocusRequest}
        onOpenChannel={onSelectChannel}
        onOpenResult={onOpenSearchResult}
        onOpenUser={(user) => onOpenDm({ pubkeys: [user.pubkey] })}
        onBrowseChannels={onBrowseChannels}
        onCreateAgent={onCreateAgent}
        onCreateChannel={onCreateChannel}
        scopeFocusRequest={scopeSearchFocusRequest}
        suggestionChannels={suggestionChannels}
      />
    </div>
  );
}

export function AppSidebarPrimaryMenu({
  homeBadgeCount,
  needsYouCount,
  onSelectNeedsYou,
  onSelectHome,
  suppressActivitySelection = false,
  selectedView,
}: AppSidebarPrimaryMenuProps) {
  return (
    <SidebarHeader
      className="relative z-40 cursor-default select-none"
      data-tauri-drag-region
      data-testid="sidebar-primary-menu"
    >
      <SidebarMenu className="sidebar-primary-menu">
        <SidebarMenuItem data-testid="sidebar-needs-you-item">
          <SidebarMenuButton
            aria-label={needsYouSummaryButtonLabel(needsYouCount)}
            data-testid="sidebar-needs-you"
            isActive={selectedView === "today"}
            onClick={(event) => {
              const button = event.currentTarget;
              onSelectNeedsYou();
              window.requestAnimationFrame(() => {
                if (button.isConnected) button.focus({ preventScroll: true });
              });
            }}
            tooltip="Needs you"
            type="button"
          >
            <ListChecks />
            <SidebarMenuLabel>Needs you</SidebarMenuLabel>
          </SidebarMenuButton>
          {needsYouCount !== undefined && needsYouCount > 0 ? (
            <SidebarMenuBadge data-testid="sidebar-needs-you-count">
              {needsYouCount}
            </SidebarMenuBadge>
          ) : null}
        </SidebarMenuItem>
        <SidebarMenuItem data-testid="sidebar-activity-item">
          <SidebarMenuButton
            data-testid="sidebar-activity-button"
            isActive={selectedView === "home" && !suppressActivitySelection}
            onClick={() => {
              onSelectHome();
              window.requestAnimationFrame(() => {
                window.requestAnimationFrame(() => {
                  document
                    .querySelector<HTMLButtonElement>(
                      '[data-testid="sidebar-activity-button"]',
                    )
                    ?.focus({ preventScroll: true });
                });
              });
            }}
            tooltip="Activity"
            type="button"
          >
            <ActivityIcon />
            <SidebarMenuLabel>Activity</SidebarMenuLabel>
          </SidebarMenuButton>
          {homeBadgeCount > 0 ? (
            <SidebarMenuBadge data-testid="sidebar-home-count">
              {Math.min(homeBadgeCount, 99)}
            </SidebarMenuBadge>
          ) : null}
        </SidebarMenuItem>
      </SidebarMenu>
    </SidebarHeader>
  );
}
