import * as React from "react";
import { useLocation } from "@tanstack/react-router";
import { ChevronDown, LogOut, Menu, Search } from "lucide-react";
import { toast } from "sonner";

import { mapShellTrailForPath } from "@/app/topBarBreadcrumbs";
import { mapCanvasTrailForHref } from "@/app/mapCanvasTrail";
import { companyMapWindowJobForRoute } from "@/features/cofounder/companyMapJobRoutes";
import { FUNCTION_DETAILS } from "@/features/cofounder/functions";
import {
  needsYouSummaryButtonLabel,
  useNeedsYouSummary,
} from "@/features/cofounder/needsYouSummary";
import {
  setCompanyMapOpenPart,
  useCompanyMapOpenPart,
} from "@/features/cofounder/companyMapOpenPart";
import type { Community } from "@/features/communities/types";
import { ProfileAvatar } from "@/features/profile/ui/ProfileAvatar";
import { ProfilePopover } from "@/features/profile/ui/ProfilePopover";
import { useSelfProfileCache } from "@/features/profile/hooks";
import { TopbarSearch } from "@/features/search/ui/TopbarSearch";
import { useIsMobile } from "@/shared/hooks/use-mobile";
import { useTheme } from "@/shared/theme/ThemeProvider";
import {
  getThemePair,
  type SyntaxThemeName,
} from "@/shared/theme/theme-loader";
import { signOutKeepData } from "@/shared/api/tauriIdentity";
import type {
  Channel,
  PresenceStatus,
  Profile,
  SearchHit,
  UserSearchResult,
  UserStatus,
} from "@/shared/api/types";
import type { UserStatusInput } from "@/features/user-status/types";
import type { SettingsSection } from "@/features/settings/ui/SettingsPanels";
import {
  Sheet,
  SheetContent,
  SheetHeader,
  SheetTitle,
} from "@/shared/ui/sheet";
import {
  ChannelsMenu,
  ChannelsMenuContent,
  ChatsMenu,
  ChatsMenuContent,
} from "./ChatsMenu";
import { HeadingPlusButton } from "./ChatMenuParts";
import type { ChannelRowActions } from "./ChatRowMenu";
import { MapShellUpdateButton } from "./MapShellUpdateButton";
import { useCommunityUnread } from "@/features/communities/useCommunityUnread";
import {
  OTHER_WORKSPACES_UNREAD_LABEL,
  otherUnreadWorkspaceIds,
} from "@/features/communities/workspaceUnread";
import { MapWorkspaceSwitcher } from "./MapWorkspaceSwitcher";
import "./MapShell.css";

type MapShellProps = {
  activeWorkspace: Community | null;
  channels: Channel[];
  currentChannelId: string | null;
  currentPubkey?: string;
  fallbackDisplayName?: string;
  onBrowseChannels: () => void;
  onClients: () => void;
  onCopyWorkspaceLink: () => void;
  onCreateAgent: () => void;
  onCreateChannel: () => void;
  onCreateWorkspace: () => void;
  onGoHome: () => void;
  onInvitePeople: () => void;
  /** The "+" beside Chats opens the new-message page. */
  onNewMessage: () => void;
  onJoinWorkspace: () => void;
  onOpenChannel: (channelId: string) => void;
  onOpenResult: (hit: SearchHit, query: string) => void;
  onOpenSearch: () => void;
  onOpenSettings: (section?: SettingsSection) => void;
  onOpenUser?: (user: UserSearchResult) => void | Promise<void>;
  onOpenWhatsAppContact: (channelId: string, waId: string) => void;
  /** Take a direct chat out of the person's chats; resolves `false` when it failed. */
  onRemoveChat?: (channelId: string) => Promise<boolean>;
  onOpenWorkspaceSettings: () => void;
  /** Mute, star and read state of channels and chats. */
  rowActions: ChannelRowActions;
  onSendFeedback?: () => void;
  onSetPresenceStatus: (status: PresenceStatus) => void;
  onSetUserStatus: (status: UserStatusInput) => void;
  onClearUserStatus: () => void;
  onSwitchWorkspace: (id: string) => void;
  onTeam: () => void;
  onNeedsYou: () => void;
  presenceStatus: PresenceStatus;
  isPresencePending: boolean;
  profile?: Profile;
  searchFocusRequest: number;
  /** Bumped by Cmd/Ctrl+F: opens search scoped to the current channel. */
  scopeSearchFocusRequest: number;
  selfUserStatus?: UserStatus;
  unreadChannelIds: ReadonlySet<string>;
  unreadChannelCounts: ReadonlyMap<string, number>;
  workspaces: Community[];
};

function MapMark({ activePart }: { activePart?: string }) {
  const partFill = (part: string, inactiveToken: string) =>
    activePart === part
      ? "hsl(var(--colony-accent))"
      : `hsl(var(${inactiveToken}))`;

  return (
    <svg aria-hidden="true" className="map-shell-map-mark" viewBox="0 0 28 28">
      <circle cx="14" cy="14" r="4.5" fill="hsl(var(--colony-fg-secondary))" />
      <circle
        cx="24"
        cy="7"
        r="3"
        data-active={activePart === "Sales" ? "true" : undefined}
        data-part="Sales"
        fill={partFill("Sales", "--colony-fg")}
      />
      <circle
        cx="24"
        cy="21"
        r="3"
        data-active={activePart === "Finance" ? "true" : undefined}
        data-part="Finance"
        fill={partFill("Finance", "--colony-border-strong")}
      />
      <circle
        cx="4"
        cy="5"
        r="3"
        data-active={activePart === "Operations" ? "true" : undefined}
        data-part="Operations"
        fill={partFill("Operations", "--colony-fg")}
      />
      <circle
        cx="3"
        cy="14"
        r="3"
        data-active={activePart === "Customer Success" ? "true" : undefined}
        data-part="Customer Success"
        fill={partFill("Customer Success", "--colony-border-strong")}
      />
      <circle
        cx="4"
        cy="23"
        r="3"
        data-active={activePart === "Brand" ? "true" : undefined}
        data-part="Brand"
        fill={partFill("Brand", "--colony-border-strong")}
      />
    </svg>
  );
}

function NeedYouButton({
  count,
  onClick,
}: {
  count: number | undefined;
  onClick: () => void;
}) {
  const label = needsYouSummaryButtonLabel(count);

  return (
    <button
      aria-label={label}
      className="map-shell-needs-button"
      data-testid="map-shell-needs-you"
      data-empty={count === 0 ? "true" : undefined}
      onClick={onClick}
      type="button"
    >
      {label}
    </button>
  );
}

function AccountMenu({
  currentPubkey,
  fallbackDisplayName,
  onOpenSettings,
  onSendFeedback,
  onSetPresenceStatus,
  onSetUserStatus,
  onClearUserStatus,
  presenceStatus,
  isPresencePending,
  profile,
  selfUserStatus,
}: Pick<
  MapShellProps,
  | "currentPubkey"
  | "fallbackDisplayName"
  | "onOpenSettings"
  | "onSendFeedback"
  | "onSetPresenceStatus"
  | "onSetUserStatus"
  | "onClearUserStatus"
  | "presenceStatus"
  | "isPresencePending"
  | "profile"
  | "selfUserStatus"
>) {
  const selfProfileCache = useSelfProfileCache();
  const isMobile = useIsMobile();
  const {
    accentColor,
    applyAppearance,
    fieldColors,
    isDark,
    selectedThemeName,
  } = useTheme();
  const [open, setOpen] = React.useState(false);
  const displayName =
    profile?.displayName?.trim() ||
    fallbackDisplayName?.trim() ||
    "Your profile";
  const toggleTheme = React.useCallback(() => {
    const paired = getThemePair(selectedThemeName as SyntaxThemeName);
    applyAppearance({
      accent: accentColor,
      field: fieldColors,
      followSystem: false,
      theme: paired ?? (isDark ? "buzz" : "buzz-dark"),
    });
  }, [accentColor, applyAppearance, fieldColors, isDark, selectedThemeName]);
  const handleSignOut = React.useCallback(async () => {
    try {
      await signOutKeepData();
    } catch (error) {
      toast.error(
        error instanceof Error
          ? error.message
          : "Sign out could not be completed.",
      );
    }
  }, []);
  const extraMenuItems = (
    <>
      <button
        className="pm-row"
        data-testid="map-shell-signout"
        onClick={() => {
          setOpen(false);
          void handleSignOut();
        }}
        role="menuitem"
        type="button"
      >
        <LogOut className="size-[1.125rem]" />
        <span className="pm-row-label">Sign out</span>
      </button>
    </>
  );

  return (
    <ProfilePopover
      additionalMenuItems={extraMenuItems}
      align="end"
      avatarDataUrl={selfProfileCache?.avatarDataUrl ?? null}
      avatarUrl={profile?.avatarUrl ?? null}
      currentStatus={presenceStatus}
      displayName={displayName}
      isDark={isDark}
      isStatusPending={isPresencePending}
      jobTitle={profile?.jobTitle ?? null}
      largeTouchTargets={isMobile}
      onClearUserStatus={onClearUserStatus}
      onOpenChange={setOpen}
      onOpenSettings={onOpenSettings}
      onSendFeedback={onSendFeedback}
      onSetStatus={onSetPresenceStatus}
      onSetUserStatus={onSetUserStatus}
      onToggleTheme={toggleTheme}
      open={open}
      placement={isMobile ? "top" : "bottom"}
      pubkey={profile?.pubkey ?? currentPubkey}
      userStatusEmoji={selfUserStatus?.emoji}
      userStatusExpiresAt={selfUserStatus?.expiresAt}
      userStatusText={selfUserStatus?.text}
      userStatusUpdatedAt={selfUserStatus?.updatedAt}
    >
      <button
        aria-label={`Open profile menu for ${displayName}`}
        className="map-shell-avatar-trigger"
        data-testid="map-shell-avatar"
        type="button"
      >
        <ProfileAvatar
          avatarDataUrl={selfProfileCache?.avatarDataUrl ?? null}
          avatarUrl={profile?.avatarUrl ?? null}
          className="map-shell-avatar-image"
          label={displayName}
          pubkey={profile?.pubkey ?? currentPubkey}
          testId="map-shell-avatar-image"
        />
      </button>
    </ProfilePopover>
  );
}

export function MapShell({
  activeWorkspace,
  channels,
  currentChannelId,
  currentPubkey,
  fallbackDisplayName,
  onBrowseChannels,
  onClients,
  onCopyWorkspaceLink,
  onCreateAgent,
  onCreateChannel,
  onCreateWorkspace,
  onGoHome,
  onInvitePeople,
  onJoinWorkspace,
  onOpenChannel,
  onOpenResult,
  onOpenSearch,
  onOpenSettings,
  onOpenUser,
  onOpenWhatsAppContact,
  onRemoveChat,
  rowActions,
  onOpenWorkspaceSettings,
  onSendFeedback,
  onSetPresenceStatus,
  onSetUserStatus,
  onClearUserStatus,
  onSwitchWorkspace,
  onTeam,
  onNeedsYou,
  onNewMessage,
  presenceStatus,
  isPresencePending,
  profile,
  searchFocusRequest,
  scopeSearchFocusRequest,
  selfUserStatus,
  unreadChannelIds,
  unreadChannelCounts,
  workspaces,
}: MapShellProps) {
  const location = useLocation();
  const { data: needsYouSummary } = useNeedsYouSummary();
  const needsYouTotal = needsYouSummary?.total;
  const mapHomeRoute =
    location.pathname === "/" || location.pathname === "/company/map";
  const openMapPart = useCompanyMapOpenPart();
  const mapCanvasTrail = mapCanvasTrailForHref(
    location.state,
    location.href,
    activeWorkspace?.id ?? "no-active-community",
  );
  const mapWindowJob =
    mapCanvasTrail?.root ??
    companyMapWindowJobForRoute(
      location.pathname,
      location.search as Record<string, unknown>,
    );
  // A profile panel docked over the map is a screen of its own: the bar shows
  // the Map button and a crumb, and Map closes the panel.
  const profileOpen =
    mapHomeRoute &&
    typeof (location.search as Record<string, unknown>).profile === "string" &&
    (location.search as Record<string, unknown>).profile !== "";
  const isHome = mapHomeRoute && openMapPart === null && !profileOpen;
  // One observer for the other workspaces, above the home / not-home switch,
  // so every screen shares one state and one poll loop.
  const { unreadByCommunity } = useCommunityUnread(
    workspaces,
    activeWorkspace?.id ?? null,
  );
  const otherUnreadIds = otherUnreadWorkspaceIds(
    workspaces,
    activeWorkspace?.id ?? null,
    unreadByCommunity,
  );
  const otherHasUnread = otherUnreadIds.size > 0;
  const activeChannel = channels.find(
    (channel) => channel.id === currentChannelId,
  );
  const trail = profileOpen
    ? { screen: "Profile" }
    : mapWindowJob
      ? {
          part: FUNCTION_DETAILS[mapWindowJob.functionId].name,
          job: mapWindowJob.jobName,
        }
      : mapHomeRoute && openMapPart
        ? {
            part: FUNCTION_DETAILS[openMapPart].name,
            job: `All of ${FUNCTION_DETAILS[openMapPart].name}`,
          }
        : mapShellTrailForPath(location.pathname, {
            channelName: activeChannel?.name,
          });
  const activePart = trail && "part" in trail ? trail.part : undefined;
  const [mobileMenuOpen, setMobileMenuOpen] = React.useState(false);
  const handleMapClick = React.useCallback(() => {
    setCompanyMapOpenPart(null);
    if (!mapHomeRoute || profileOpen) onGoHome();
  }, [mapHomeRoute, onGoHome, profileOpen]);
  const profileMenu = (
    <AccountMenu
      currentPubkey={currentPubkey}
      fallbackDisplayName={fallbackDisplayName}
      isPresencePending={isPresencePending}
      onClearUserStatus={onClearUserStatus}
      onOpenSettings={onOpenSettings}
      onSendFeedback={onSendFeedback}
      onSetPresenceStatus={onSetPresenceStatus}
      onSetUserStatus={onSetUserStatus}
      presenceStatus={presenceStatus}
      profile={profile}
      selfUserStatus={selfUserStatus}
    />
  );
  const chatProps = {
    channels,
    currentPubkey,
    fallbackDisplayName,
    profile,
    unreadChannelIds,
    unreadChannelCounts,
    onOpenChannel,
    onOpenWhatsAppContact,
    onRemoveChat,
    onBrowseChannels,
    onNewMessage,
    rowActions,
  };

  return (
    <header
      className="map-shell-bar"
      data-home={isHome ? "true" : undefined}
      data-testid="map-shell-bar"
    >
      <div className="map-shell-left">
        {isHome ? (
          <MapWorkspaceSwitcher
            activeWorkspace={activeWorkspace}
            onCopyWorkspaceLink={onCopyWorkspaceLink}
            onCreateWorkspace={onCreateWorkspace}
            onInvitePeople={onInvitePeople}
            onJoinWorkspace={onJoinWorkspace}
            onOpenWorkspaceSettings={onOpenWorkspaceSettings}
            onSwitchWorkspace={onSwitchWorkspace}
            unreadWorkspaceIds={otherUnreadIds}
            workspaces={workspaces}
          />
        ) : (
          <>
            <button
              aria-label={`Company map${otherHasUnread ? `, ${OTHER_WORKSPACES_UNREAD_LABEL}` : ""}`}
              className="map-shell-map-button"
              data-testid="map-shell-map-button"
              onClick={handleMapClick}
              type="button"
            >
              <MapMark activePart={activePart} />
              <span>Map</span>
              <ChevronDown aria-hidden="true" className="size-3.5" />
              {otherHasUnread ? (
                <span
                  className="map-shell-unread-dot map-shell-unread-dot-map"
                  data-testid="map-shell-map-unread-dot"
                />
              ) : null}
            </button>
            {trail ? (
              <nav
                aria-label="Breadcrumb"
                className="map-shell-trail"
                data-testid="map-shell-trail"
              >
                {"part" in trail ? (
                  <>
                    <span className="map-shell-trail-part">{trail.part}</span>
                    <span
                      aria-hidden="true"
                      className="map-shell-trail-separator"
                    >
                      /
                    </span>
                    <span className="map-shell-trail-job">{trail.job}</span>
                  </>
                ) : (
                  <span className="map-shell-trail-screen">{trail.screen}</span>
                )}
              </nav>
            ) : null}
          </>
        )}
      </div>
      <div className="map-shell-spacer" />
      <div className="map-shell-desktop-actions">
        <ChatsMenu {...chatProps} />
        <ChannelsMenu {...chatProps} />
        <nav aria-label="Company" className="map-shell-company-nav">
          <button
            className="map-shell-nav-button"
            data-testid="map-shell-customers"
            onClick={onClients}
            type="button"
          >
            Customers
          </button>
          <button
            className="map-shell-nav-button"
            data-testid="map-shell-team"
            onClick={onTeam}
            type="button"
          >
            Team
          </button>
        </nav>
        <div className="map-shell-search">
          <TopbarSearch
            channels={channels}
            currentChannelId={currentChannelId}
            currentPubkey={currentPubkey}
            focusRequest={searchFocusRequest}
            scopeFocusRequest={scopeSearchFocusRequest}
            onBrowseChannels={onBrowseChannels}
            onCreateAgent={onCreateAgent}
            onCreateChannel={onCreateChannel}
            onOpenChannel={onOpenChannel}
            onOpenResult={onOpenResult}
            onOpenUser={onOpenUser}
            variant="icon"
          />
        </div>
        <MapShellUpdateButton />
        <NeedYouButton count={needsYouTotal} onClick={onNeedsYou} />
        {profileMenu}
      </div>
      <div className="map-shell-mobile-actions">
        <MapShellUpdateButton />
        <NeedYouButton count={needsYouTotal} onClick={onNeedsYou} />
        <button
          aria-expanded={mobileMenuOpen}
          aria-haspopup="dialog"
          aria-label="Open menu"
          className="map-shell-icon-button"
          data-testid="map-shell-mobile-menu-button"
          onClick={() => setMobileMenuOpen(true)}
          type="button"
        >
          <Menu aria-hidden="true" />
        </button>
        <Sheet onOpenChange={setMobileMenuOpen} open={mobileMenuOpen}>
          <SheetContent
            aria-describedby={undefined}
            className="map-shell-mobile-sheet"
            data-testid="map-shell-mobile-sheet"
            side="bottom"
          >
            <div aria-hidden="true" className="map-shell-sheet-handle" />
            <SheetHeader className="map-shell-sheet-header">
              <SheetTitle>Menu</SheetTitle>
            </SheetHeader>
            <nav aria-label="Company" className="map-shell-mobile-nav">
              <button
                onClick={() => {
                  setMobileMenuOpen(false);
                  onClients();
                }}
                type="button"
              >
                Customers
              </button>
              <button
                onClick={() => {
                  setMobileMenuOpen(false);
                  onTeam();
                }}
                type="button"
              >
                Team
              </button>
              <button
                onClick={() => {
                  setMobileMenuOpen(false);
                  onOpenSearch();
                }}
                type="button"
              >
                <Search
                  aria-hidden="true"
                  className="map-shell-mobile-search-icon"
                />
                Search
              </button>
            </nav>
            <div className="map-shell-group-heading-row">
              <h2 className="map-shell-group-heading">Channels</h2>
              <HeadingPlusButton
                label="Browse channels"
                onClick={() => {
                  setMobileMenuOpen(false);
                  onBrowseChannels();
                }}
                testId="map-shell-channels-plus"
              />
            </div>
            <div className="map-shell-mobile-channels">
              <ChannelsMenuContent
                channels={channels}
                currentPubkey={currentPubkey}
                hideDefaultGroupHeading
                rowActions={rowActions}
                onOpenChannel={(channelId) => {
                  setMobileMenuOpen(false);
                  onOpenChannel(channelId);
                }}
                unreadChannelCounts={unreadChannelCounts}
                unreadChannelIds={unreadChannelIds}
              />
            </div>
            <div className="map-shell-group-heading-row">
              <h2 className="map-shell-group-heading">Chats</h2>
              <HeadingPlusButton
                label="New message"
                onClick={() => {
                  setMobileMenuOpen(false);
                  onNewMessage();
                }}
                testId="map-shell-chats-plus"
              />
            </div>
            <div className="map-shell-mobile-chats">
              <ChatsMenuContent
                {...chatProps}
                onNewMessage={undefined}
                onOpenChannel={(channelId) => {
                  setMobileMenuOpen(false);
                  onOpenChannel(channelId);
                }}
                onOpenWhatsAppContact={(channelId, waId) => {
                  setMobileMenuOpen(false);
                  onOpenWhatsAppContact(channelId, waId);
                }}
              />
            </div>
            <div className="map-shell-mobile-account">{profileMenu}</div>
          </SheetContent>
        </Sheet>
      </div>
    </header>
  );
}
