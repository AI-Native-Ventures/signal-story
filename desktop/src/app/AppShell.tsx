import * as React from "react";
import { ProtectedGlobalOverlay } from "@protected-feature-components";
import { useQueryClient } from "@tanstack/react-query";
import { Outlet, useLocation } from "@tanstack/react-router";
import { deriveShellRoute, markAllReadSources } from "@/app/AppShell.helpers";
import { useTerminalContext } from "@/app/useTerminalContext";
import { AppShellProvider } from "@/app/AppShellContext";
import { AppShellOverlays } from "@/app/AppShellOverlays";
import { AppShellChannelSurface } from "@/app/AppShellChannelSurface";
import { AppShellFrame } from "@/app/AppShellFrame";
import { AppTopChrome } from "@/app/AppTopChrome";
import { MobileNavigationHeader } from "@/app/MobileNavigationHeader";
import { useIsMobile } from "@/shared/hooks/use-mobile";
import { useAppNavigation } from "@/app/navigation/useAppNavigation";
import { useBackForwardControls } from "@/app/navigation/useBackForwardControls";
import { useChannelBrowserDialog } from "@/app/useChannelBrowserDialog";
import { useMarkAsReadShortcuts } from "@/app/useMarkAsReadShortcuts";
import { useSettingsShortcuts } from "@/app/useSettingsShortcuts";
import { useAppShellKeyboardShortcuts } from "@/app/useAppShellKeyboardShortcuts";
import { listenForChannelSearchRequests } from "@/shared/lib/channelSearchRequest";
import { useAppShellDesktopNotifications } from "@/app/useAppShellDesktopNotifications";
import { useAppShellLifecycleEffects } from "@/app/useAppShellLifecycleEffects";
import { useChannelActivityProjection } from "@/app/useChannelActivityProjection";
import { useTauriWindowDrag } from "@/app/useTauriWindowDrag";
import { useWebviewZoomShortcuts } from "@/app/useWebviewZoomShortcuts";
import {
  channelsQueryKey,
  useChannelsQuery,
  useCreateChannelMutation,
  useHideDmMutation,
  useOpenDmMutation,
} from "@/features/channels/hooks";
import { useDmResurfaceFromMessages } from "@/features/channels/useDmResurfaceFromMessages";
import { useUnreadChannels } from "@/features/channels/useUnreadChannels";
import { useMembershipNotifications } from "@/features/channels/useMembershipNotifications";
import { useFeedItemState } from "@/features/home/useFeedItemState";
import { useThreadFollows } from "@/features/messages/lib/useThreadFollows";
import {
  useHomeFeedNotifications,
  useHomeFeedNotificationState,
} from "@/features/notifications/hooks";
import { PreventSleepProvider } from "@/features/agents/usePreventSleep";
import { requestOpenCreateAgent } from "@/features/agents/openCreateAgentEvent";
import { useAgentsDataRefresh } from "@/features/agents/lib/useAgentsDataRefresh";
import { useManagedAgentRuntimeReconciliation } from "@/features/agents/useManagedAgentRuntimeReconciliation";
import { useAutoRestartPolicy } from "@/features/agents/lib/useAutoRestartPolicy";
import { useCofounderScoutKeepAlive } from "@/features/cofounder/useCofounderScoutKeepAlive";
import { useCloudBundleSync } from "@/features/agents/placement/useCloudBundleSync";
import { usePlacementSync } from "@/features/agents/placement/usePlacementSync";
import { useMentionReconciler } from "@/features/messages/ui/useMentionReconciler";
import { usePersonaSync } from "@/features/agents/lib/usePersonaSync";
import { useAgentObserverIngestion } from "@/features/agents/useAgentObserverIngestion";
import { AgentManagementDialogs } from "@/features/agents/ui/AgentManagementDialogs";
import { RequestedAgentCreateDialogs } from "@/features/agents/ui/RequestedAgentCreateDialogs";
import { RequestedSnapshotImportDialog } from "@/features/agents/ui/RequestedSnapshotImportDialog";
import { useProfileQuery } from "@/features/profile/hooks";
import { SendFeedbackController } from "@/features/settings/ui/SendFeedbackController";
import {
  DEFAULT_SETTINGS_SECTION,
  type SettingsSection,
  isSettingsSection,
} from "@/features/settings/ui/SettingsPanels";
import { AppSidebar } from "@/features/sidebar/ui/AppSidebar";
import "@/features/settings/ui/AppearanceWorkspaceSelection.css";
import { requestFocusedThreadClose } from "@/features/channels/focusedThreadCloseRequest";
import { useChannelMutes } from "@/features/sidebar/lib/useChannelMutes";
import { useChannelStars } from "@/features/sidebar/lib/useChannelStars";
import { useCommunities } from "@/features/communities/useCommunities";
import { useMembershipDenialWatcher } from "@/features/communities/useMembershipDenialWatcher";
import { plainRelayErrorMessage } from "@/shared/lib/relayError";
import { relayClient } from "@/shared/api/relayClient";
import { useIdentityQuery } from "@/shared/api/hooks";
import { useRelayAutoHeal } from "@/shared/api/useRelayAutoHeal";
import { useWebviewScrollBoundaryLock } from "@/shared/hooks/useWebviewScrollBoundaryLock";
import { joinChannel } from "@/shared/api/tauri";
import type { ChannelVisibility, SearchHit } from "@/shared/api/types";
import { ChannelNavigationProvider } from "@/shared/context/ChannelNavigationContext";
import { useAppDeepLinks } from "@/shared/useAppDeepLinks";
import { SidebarProvider } from "@/shared/ui/sidebar";
import { RelayConnectionOverlay } from "@/app/RelayConnectionOverlay";
import { useSidebarRelayConnectionCard } from "@/features/sidebar/ui/useSidebarRelayConnectionCard";
import { AppShellTrayMenu } from "@/app/useAppShellTrayMenu";
import { AppProfilePanelProvider } from "@/app/AppProfilePanelProvider";
import { LazySettingsScreen } from "@/app/LazySettingsScreen";
export function AppShell() {
  useWebviewZoomShortcuts();
  useTauriWindowDrag();
  useWebviewScrollBoundaryLock();
  const communitiesHook = useCommunities();
  const location = useLocation();
  const isNarrowWindow = useIsMobile();
  const { selectedChannelId, selectedView } = React.useMemo(
    () => deriveShellRoute(location.pathname),
    [location.pathname],
  );
  const [isChannelManagementOpen, setIsChannelManagementOpen] =
    React.useState(false);
  const [managedChannelId, setManagedChannelId] = React.useState<string | null>(
    null,
  );
  const [searchFocusRequest, setSearchFocusRequest] = React.useState(0);
  const [scopeSearchFocusRequest, setScopeSearchFocusRequest] =
    React.useState(0);
  const [isCreateChannelOpen, setIsCreateChannelOpen] = React.useState(false);
  const [isSendFeedbackOpen, setIsSendFeedbackOpen] = React.useState(false);
  const mainInsetRef = React.useRef<HTMLElement>(null);
  const queryClient = useQueryClient();
  useManagedAgentRuntimeReconciliation(communitiesHook.communities); // sync storage snapshot
  useMembershipDenialWatcher(communitiesHook.activeCommunity?.id ?? null);
  const {
    goChannel,
    goHome,
    goNewMessage,
    goTeam,
    goClients,
    goNeedsYou,
    goSettings,
    closeSettings,
    openSearchHit,
  } = useAppNavigation();
  const handleSidebarChannelSelect = React.useCallback(
    (channelId: string) => {
      void goChannel(channelId);
    },
    [goChannel],
  );
  const { canGoBack, canGoForward, goBack, goForward } =
    useBackForwardControls();
  // Settings lives in history so back returns to the previous app entry.
  const settingsOpen = location.pathname === "/settings";
  const showAppTopChrome =
    !settingsOpen &&
    // Activity draws its own header; on a narrow window the sidebar drawer's
    // only handle is the shell bar, so it stays there.
    (location.pathname !== "/" || isNarrowWindow) &&
    location.pathname !== "/messages/new" &&
    selectedView !== "channel";
  const locationSearchSection = (location.search as { section?: unknown })
    .section;
  const settingsSection: SettingsSection = isSettingsSection(
    locationSearchSection,
  )
    ? locationSearchSection
    : DEFAULT_SETTINGS_SECTION;
  const identityQuery = useIdentityQuery();
  const { mutedChannelIds, muteChannel, unmuteChannel } = useChannelMutes(
    identityQuery.data?.pubkey,
    communitiesHook.activeCommunity?.relayUrl,
  );
  const { starredChannelIds, starChannel, unstarChannel } = useChannelStars(
    identityQuery.data?.pubkey,
    communitiesHook.activeCommunity?.relayUrl,
  );
  usePersonaSync(
    identityQuery.data?.pubkey,
    communitiesHook.activeCommunity?.relayUrl,
  );
  useAgentsDataRefresh();
  // Chunk F: auto-restart drifted idle agents (per-agent opt-out, default ON).
  useAutoRestartPolicy();
  // The relay-side check that no mention to a local agent goes unanswered,
  // whatever the send path did (GATE-303), and the catch-up at launch.
  useMentionReconciler();
  // Where each agent works (This Mac or the cloud): keeps this Mac from running
  // a second copy of an agent that works in the cloud.
  usePlacementSync();
  // Makes this Mac's agents cloud-ready in the background, when the relay says
  // this account may use cloud agents.
  useCloudBundleSync();
  // Co-founder mode starts Scout by itself: the owner never messages it first.
  useCofounderScoutKeepAlive();
  // Owner-global observer ingestion: receives + decrypts agent observer
  // frames and keeps derived active-turn liveness in sync app-wide, so no
  // individual screen/panel has to mount its own bridge for ingestion.
  // Intentionally mounted without a `startupReady`/identity guard: before
  // `currentPubkey` resolves the hook ingests managed agents only, and
  // relay-owned agents join automatically once identity arrives. Adding a
  // guard here would drop managed-agent coverage during startup.
  useAgentObserverIngestion();
  const profileQuery = useProfileQuery();
  useRelayAutoHeal();
  useMembershipNotifications(identityQuery.data?.pubkey);
  const { feedProfilesQuery, homeFeedQuery, notificationSettings } =
    useHomeFeedNotifications(identityQuery.data?.pubkey);
  const feedItemState = useFeedItemState(identityQuery.data?.pubkey);
  const channelsQuery = useChannelsQuery();
  const channels = channelsQuery.data ?? [];
  const refetchHomeFeedFromLiveSignal = React.useEffectEvent(() => {
    void homeFeedQuery.refetch();
  });
  const { refetch: refetchChannels } = channelsQuery;
  const channelsErrorMessage =
    channelsQuery.error instanceof Error
      ? channelsQuery.error.message
      : undefined;
  // People see a plain sentence; the relay's own text goes to the log only.
  const channelsErrorDisplay = channelsErrorMessage
    ? plainRelayErrorMessage(channelsErrorMessage)
    : undefined;
  React.useEffect(() => {
    if (channelsErrorMessage) {
      console.warn("[sidebar] channels request failed:", channelsErrorMessage);
    }
  }, [channelsErrorMessage]);
  const relayConnectionCard = useSidebarRelayConnectionCard(
    channelsErrorMessage,
    communitiesHook.activeCommunity?.relayUrl,
    `${communitiesHook.activeCommunity?.id ?? "none"}-${communitiesHook.reinitKey}`,
  );
  const memberChannels = React.useMemo(
    () => channels.filter((channel) => channel.isMember),
    [channels],
  );
  const sidebarChannels = React.useMemo(
    () => memberChannels.filter((channel) => channel.archivedAt === null),
    [memberChannels],
  );
  const { activeChannel } = useTerminalContext({
    channelId: selectedChannelId,
    channels,
    locationSearch: location.search,
    pubkey: identityQuery.data?.pubkey,
    relayUrl: communitiesHook.activeCommunity?.relayUrl,
  });
  const managedChannel = React.useMemo(() => {
    const targetChannelId = managedChannelId ?? selectedChannelId;
    return targetChannelId
      ? (channels.find((channel) => channel.id === targetChannelId) ?? null)
      : null;
  }, [channels, managedChannelId, selectedChannelId]);
  const {
    handleChannelNotification,
    handleDmNotification,
    handleThreadReplyDesktopNotification,
  } = useAppShellDesktopNotifications({
    channels,
    enabled: true,
    goChannel,
    goHome,
    notificationSettings: notificationSettings.settings,
    openSearchHit,
    pubkey: identityQuery.data?.pubkey,
  });
  const {
    followedRootIds,
    isFollowing: isFollowingThread,
    followThread,
    unfollowThread,
  } = useThreadFollows(identityQuery.data?.pubkey);
  const {
    markAllChannelsRead: markAllChannelReadMarkers,
    markChannelRead,
    markChannelUnread,
    clearChannelUnreadSource,
    unreadChannelIds,
    topLevelUnreadChannelIds,
    unreadChannelCounts,
    highPriorityUnreadChannelIds,
    unreadChannelNotificationCount,
    getEffectiveTimestamp: getChannelReadAt,
    getOwnTimestamp: getOwnReadAt,
    readStateVersion,
    setContextParentResolver,
    participatedRootIds,
    authoredRootIds,
    mentionedRootIds,
    recordThreadInteraction,
    threadActivityItems,
    mutedRootIds,
    muteThread,
    unmuteThread,
  } = useUnreadChannels(sidebarChannels, activeChannel, {
    pubkey: identityQuery.data?.pubkey,
    relayClient,
    relayUrl: communitiesHook.activeCommunity?.relayUrl,
    currentPubkey: identityQuery.data?.pubkey,
    mutedChannelIds,
    notifyForActiveChannel: notificationSettings.settings.notifyWhileViewing,
    onChannelMessage: handleChannelNotification,
    onDmMessage: handleDmNotification,
    onLiveMention: refetchHomeFeedFromLiveSignal,
    onThreadReplyDesktopNotification: handleThreadReplyDesktopNotification,
    followedRootIds,
  });

  const {
    getThreadReadAt,
    markThreadRead,
    getMessageReadAt,
    getChannelActivityItemReadAt,
    markMessageRead,
    threadActivityFeedItems,
    locallyUnreadFeedItems,
    unreadThreadFeedItems,
    unreadThreadChannelIds,
  } = useChannelActivityProjection({
    channels,
    feed: homeFeedQuery.data?.feed,
    unreadFeedItemIds: feedItemState.unreadSet,
    getChannelReadAt,
    getOwnReadAt,
    markChannelRead,
    readStateVersion,
    threadActivityItems,
    mutedRootIds,
  });
  const markAllChannelsRead = React.useCallback(() => {
    markAllReadSources({
      activeChannelId: activeChannel?.id ?? null,
      channelActivityItems: unreadThreadFeedItems,
      markAllChannelReadMarkers,
      markActiveChannelRead: (channelId, createdAt) =>
        markChannelRead(channelId, new Date(createdAt * 1_000).toISOString()),
      undoUnreadFeedItem: feedItemState.undoUnread,
      unreadFeedItemIds: feedItemState.unreadSet,
    });
  }, [
    activeChannel?.id,
    feedItemState.undoUnread,
    feedItemState.unreadSet,
    markAllChannelReadMarkers,
    markChannelRead,
    unreadThreadFeedItems,
  ]);

  const { homeBadgeCount, homeBadgeCountExcludingHighPriority } =
    useHomeFeedNotificationState(
      homeFeedQuery.data,
      identityQuery.data?.pubkey,
      notificationSettings.settings,
      notificationSettings.setDesktopEnabled,
      true,
      selectedView === "home" && !settingsOpen,
      getChannelReadAt,
      readStateVersion,
      highPriorityUnreadChannelIds,
      feedProfilesQuery.data?.profiles,
      mutedChannelIds,
      feedItemState.unreadSet,
      threadActivityFeedItems,
      getThreadReadAt,
      getMessageReadAt,
      channels,
    );
  const isNotifiedForThread = React.useCallback(
    (rootId: string) =>
      !mutedRootIds.has(rootId) &&
      (followedRootIds.has(rootId) ||
        participatedRootIds.has(rootId) ||
        authoredRootIds.has(rootId) ||
        mentionedRootIds.has(rootId)),
    [
      followedRootIds,
      mutedRootIds,
      participatedRootIds,
      authoredRootIds,
      mentionedRootIds,
    ],
  );

  const handleFollowThread = React.useCallback(
    (rootId: string) => {
      followThread(rootId);
      unmuteThread(rootId);
    },
    [followThread, unmuteThread],
  );

  const handleUnfollowThread = React.useCallback(
    (rootId: string) => {
      unfollowThread(rootId);
      muteThread(rootId);
    },
    [unfollowThread, muteThread],
  );

  const createChannelMutation = useCreateChannelMutation();
  const { mutateAsync: openDm } = useOpenDmMutation();
  const hideDmMutation = useHideDmMutation();
  useDmResurfaceFromMessages({
    pubkey: identityQuery.data?.pubkey,
    relayUrl: communitiesHook.activeCommunity?.relayUrl,
    reopen: openDm,
  });
  const {
    browseDialogType,
    openBrowseChannels: handleOpenBrowseChannels,
    onBrowseDialogOpenChange: handleBrowseDialogOpenChange,
    getCreateSuccess,
  } = useChannelBrowserDialog(() => void refetchChannels());
  const handleOpenSearch = React.useCallback(() => {
    setSearchFocusRequest((request) => request + 1);
    void refetchChannels();
  }, [refetchChannels]);
  const handleOpenChannelSearch = React.useCallback(() => {
    setScopeSearchFocusRequest((request) => request + 1);
    void refetchChannels();
  }, [refetchChannels]);
  React.useEffect(
    () => listenForChannelSearchRequests(handleOpenChannelSearch),
    [handleOpenChannelSearch],
  );

  const handleBrowseChannelJoin = React.useCallback(
    async (channelId: string) => {
      await joinChannel(channelId);
      await queryClient.invalidateQueries({ queryKey: channelsQueryKey });
    },
    [queryClient],
  );

  const handleCreateChannel = React.useCallback(
    async (
      {
        description,
        name,
        visibility,
        ttlSeconds,
      }: {
        name: string;
        description?: string;
        visibility: ChannelVisibility;
        ttlSeconds?: number;
      },
      onCreated?: (channelId: string) => void,
    ) => {
      const createdChannel = await createChannelMutation.mutateAsync({
        name,
        description,
        channelType: "stream",
        visibility,
        ttlSeconds,
      });

      await goChannel(createdChannel.id);
      onCreated?.(createdChannel.id);
    },
    [createChannelMutation, goChannel],
  );
  const handleBrowseChannelCreate = React.useCallback(
    async (input: {
      name: string;
      description?: string;
      visibility: ChannelVisibility;
      ttlSeconds?: number;
    }) => {
      await handleCreateChannel(input, getCreateSuccess() ?? undefined);
    },
    [handleCreateChannel, getCreateSuccess],
  );

  /** Resolves whether the chat was taken out, so a caller can say when it was not. */
  const handleHideDm = React.useCallback(
    async (channelId: string): Promise<boolean> => {
      try {
        await hideDmMutation.mutateAsync(channelId);
      } catch {
        return false;
      }

      if (selectedChannelId === channelId) {
        void goHome();
      }
      return true;
    },
    [goHome, hideDmMutation.mutateAsync, selectedChannelId],
  );
  const handleOpenSettings = React.useCallback(
    (section: SettingsSection = DEFAULT_SETTINGS_SECTION) => {
      setIsChannelManagementOpen(false);
      void goSettings(section);
    },
    [goSettings],
  );
  const handleCloseSettings = React.useCallback(
    () => closeSettings(),
    [closeSettings],
  );
  // Section switches rewrite the settings entry rather than stacking one
  // history entry per section, so back always exits settings in one step.
  const handleSettingsSectionChange = React.useCallback(
    (section: SettingsSection) => {
      void goSettings(section, { replace: true });
    },
    [goSettings],
  );

  const handleOpenSearchResult = React.useCallback(
    (hit: SearchHit, query: string) => {
      void openSearchHit(hit, { query });
    },
    [openSearchHit],
  );
  const settingsContent = (
    <React.Suspense fallback={null}>
      <LazySettingsScreen
        canGoBack={canGoBack}
        canGoForward={canGoForward}
        currentPubkey={identityQuery.data?.pubkey}
        fallbackDisplayName={identityQuery.data?.displayName}
        isUpdatingDesktopNotifications={
          notificationSettings.isUpdatingDesktopEnabled
        }
        notificationErrorMessage={notificationSettings.errorMessage}
        notificationPermission={notificationSettings.permission}
        notificationSettings={notificationSettings.settings}
        onClose={handleCloseSettings}
        onGoBack={goBack}
        onGoForward={goForward}
        onSectionChange={handleSettingsSectionChange}
        onSetDesktopNotificationsEnabled={
          notificationSettings.setDesktopEnabled
        }
        onSetHomeBadgeEnabled={notificationSettings.setHomeBadgeEnabled}
        onSetSlotAlertsEnabled={notificationSettings.setSlotAlertsEnabled}
        onSetNotifyWhileViewing={notificationSettings.setNotifyWhileViewing}
        onSetAllSlotAlertsEnabled={notificationSettings.setAllSlotAlertsEnabled}
        onSetSoundForSlot={notificationSettings.setSoundForSlot}
        section={settingsSection}
      />
    </React.Suspense>
  );
  useAppShellLifecycleEffects({
    desktopBadgeEnabled: true,
    homeBadgeCountExcludingHighPriority,
    topLevelUnreadChannelIds,
    unreadChannelNotificationCount,
  });
  useAppDeepLinks();
  const handleOpenCreateChannel = React.useCallback(
    () => setIsCreateChannelOpen(true),
    [],
  );
  useAppShellKeyboardShortcuts({
    canSearchCurrentChannel:
      selectedView === "channel" && Boolean(activeChannel),
    disabled: settingsOpen,
    onBrowseChannels: handleOpenBrowseChannels,
    onCreateChannel: handleOpenCreateChannel,
    onGoHome: goHome,
    onNewMessage: goNewMessage,
    onSearchCurrentChannel: handleOpenChannelSearch,
    onSearchEverything: handleOpenSearch,
  });
  useSettingsShortcuts({
    onClose: handleCloseSettings,
    onOpenSettings: handleOpenSettings,
    open: settingsOpen,
  });
  useMarkAsReadShortcuts({
    activeChannelId: activeChannel?.id ?? null,
    activeChannelLastMessageAt: activeChannel?.lastMessageAt,
    markAllChannelsRead,
    markChannelRead,
    selectedView,
  });
  return (
    <PreventSleepProvider>
      <AppShellTrayMenu
        channels={channels}
        goChannel={goChannel}
        openCreateChannel={handleOpenCreateChannel}
      />
      <ChannelNavigationProvider channels={channels}>
        <AppShellProvider
          value={{
            navigationHistory: { canGoBack, canGoForward, goBack, goForward },
            markAllChannelsRead,
            markChannelRead,
            markChannelUnread,
            clearChannelUnreadSource,
            openBrowseChannels: handleOpenBrowseChannels,
            openCreateChannel: handleOpenCreateChannel,
            openChannelManagement: (channelId?: string) => {
              setManagedChannelId(
                typeof channelId === "string" ? channelId : null,
              );
              setIsChannelManagementOpen(true);
            },
            getChannelReadAt,
            getThreadReadAt,
            markThreadRead,
            getMessageReadAt,
            getChannelActivityItemReadAt,
            markMessageRead,
            readStateVersion,
            setContextParentResolver,
            followThread: handleFollowThread,
            unfollowThread: handleUnfollowThread,
            isFollowingThread,
            isNotifiedForThread,
            recordThreadInteraction,
            isThreadMuted: (rootId) => mutedRootIds.has(rootId),
            threadActivityItems,
            threadActivityFeedItems,
            locallyUnreadFeedItems,
            unreadThreadFeedItems,
            unreadThreadChannelIds,
            topLevelUnreadChannelIds,
            hasSidebarUnreadProjections: true,
            feedItemState,
            onOpenSettings: handleOpenSettings,
          }}
        >
          <AppShellFrame>
            <SidebarProvider
              className="relative z-10 min-h-0 min-w-0 flex-1 flex-col overflow-visible"
              data-colony-workspace-route={
                !settingsOpen &&
                (location.pathname.startsWith("/today/") ||
                  location.pathname.startsWith("/navigation/") ||
                  selectedView === "channel")
                  ? "true"
                  : undefined
              }
              data-testid="app-sidebar-layer"
            >
              <AppProfilePanelProvider>
                {settingsOpen ? (
                  <div className="flex min-h-0 flex-1 overflow-hidden">
                    {settingsContent}
                  </div>
                ) : (
                  <div
                    className="relative flex min-h-0 flex-1 overflow-visible"
                    data-colony-workspace-frame-content
                  >
                    <AppSidebar
                      activeCommunity={communitiesHook.activeCommunity}
                      channels={sidebarChannels}
                      currentPubkey={identityQuery.data?.pubkey}
                      errorMessage={channelsErrorDisplay}
                      fallbackDisplayName={identityQuery.data?.displayName}
                      homeBadgeCount={homeBadgeCount}
                      relayConnectionCard={relayConnectionCard}
                      isCreatingChannel={createChannelMutation.isPending}
                      isLoading={channelsQuery.isLoading}
                      isCreateChannelOpen={isCreateChannelOpen}
                      onNewMessage={goNewMessage}
                      onBackgroundClick={requestFocusedThreadClose}
                      onCreateChannelOpenChange={setIsCreateChannelOpen}
                      onSendFeedback={() => setIsSendFeedbackOpen(true)}
                      onCreateAgent={() => requestOpenCreateAgent()}
                      onCreateChannel={handleCreateChannel}
                      onHideDm={handleHideDm}
                      onMarkAllChannelsRead={markAllChannelsRead}
                      onMarkChannelRead={markChannelRead}
                      onMarkChannelUnread={markChannelUnread}
                      onBrowseChannels={handleOpenBrowseChannels}
                      onOpenDm={async ({ pubkeys }) => {
                        const directMessage = await openDm({ pubkeys });
                        await goChannel(directMessage.id);
                      }}
                      onSelectChannel={handleSidebarChannelSelect}
                      onOpenSearchResult={handleOpenSearchResult}
                      searchChannels={channels}
                      searchFocusRequests={[
                        searchFocusRequest,
                        scopeSearchFocusRequest,
                      ]}
                      onSelectHome={() => void goHome()}
                      onSelectNeedsYou={() => void goNeedsYou()}
                      onSelectTeam={() => void goTeam()}
                      onSelectClients={() => void goClients()}
                      onSelectSettings={handleOpenSettings}
                      profile={profileQuery.data}
                      showSidebarCollapseButton
                      selectedChannelId={selectedChannelId}
                      selectedView={selectedView}
                      unreadChannelIds={unreadChannelIds}
                      {...{ highPriorityUnreadChannelIds }}
                      previewActivityChannelIds={unreadThreadChannelIds}
                      unreadChannelCounts={unreadChannelCounts}
                      mutedChannelIds={mutedChannelIds}
                      onMuteChannel={muteChannel}
                      onUnmuteChannel={unmuteChannel}
                      starredChannelIds={starredChannelIds}
                      onStarChannel={starChannel}
                      onUnstarChannel={unstarChannel}
                    />
                    <AppShellChannelSurface
                      topChrome={
                        isNarrowWindow ? (
                          <MobileNavigationHeader
                            activeWorkspace={communitiesHook.activeCommunity}
                          />
                        ) : showAppTopChrome ? (
                          <AppTopChrome
                            canGoBack={canGoBack}
                            canGoForward={canGoForward}
                            onGoBack={goBack}
                            onGoForward={goForward}
                          />
                        ) : null
                      }
                      mainInsetRef={mainInsetRef}
                    >
                      <Outlet />
                    </AppShellChannelSurface>
                    <RelayConnectionOverlay
                      card={relayConnectionCard}
                      errorMessage={channelsErrorDisplay}
                      placement="sidebar"
                    />
                  </div>
                )}
                <RequestedAgentCreateDialogs />
                <RequestedSnapshotImportDialog />
                <AgentManagementDialogs />
                <AppShellOverlays
                  activeChannel={managedChannel}
                  browseDialogType={browseDialogType}
                  channels={channels}
                  currentPubkey={identityQuery.data?.pubkey}
                  isChannelManagementOpen={isChannelManagementOpen}
                  isCreatingBrowseChannel={createChannelMutation.isPending}
                  onBrowseChannelJoin={handleBrowseChannelJoin}
                  onBrowseChannelCreate={handleBrowseChannelCreate}
                  onBrowseDialogOpenChange={handleBrowseDialogOpenChange}
                  onChannelManagementOpenChange={(open) => {
                    setIsChannelManagementOpen(open);
                    if (!open) {
                      setManagedChannelId(null);
                    }
                  }}
                  onDeleteActiveChannel={() => {
                    setIsChannelManagementOpen(false);
                    setManagedChannelId(null);
                    void goHome({ replace: true });
                  }}
                  onSelectChannel={(channelId) => {
                    void goChannel(channelId);
                  }}
                  relayUrl={communitiesHook.activeCommunity?.relayUrl}
                />
                <SendFeedbackController
                  onOpenChange={setIsSendFeedbackOpen}
                  open={isSendFeedbackOpen}
                />
                <ProtectedGlobalOverlay />
              </AppProfilePanelProvider>
            </SidebarProvider>
          </AppShellFrame>
        </AppShellProvider>
      </ChannelNavigationProvider>
    </PreventSleepProvider>
  );
}
