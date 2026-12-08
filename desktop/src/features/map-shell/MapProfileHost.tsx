import * as React from "react";

import { useAppNavigation } from "@/app/navigation/useAppNavigation";
import { useOpenDmMutation } from "@/features/channels/hooks";
import {
  type ProfilePanelTab,
  type ProfilePanelView,
  UserProfilePanel,
} from "@/features/profile/ui/UserProfilePanel";
import {
  profilePanelTabFromSearch,
  profilePanelViewFromSearch,
} from "@/features/profile/ui/UserProfilePanelUtils";
import { useIdentityQuery } from "@/shared/api/hooks";
import { useHistorySearchState } from "@/shared/hooks/useHistorySearchState";
import { useThreadPanelWidth } from "@/shared/hooks/useThreadPanelWidth";

const PROFILE_SEARCH_KEYS = ["profile", "profileTab", "profileView"] as const;

/**
 * Where a person's profile panel opens in the map shell: the map home with
 * `?profile=<pubkey>`. On a wide screen MapCanvasRouteSurface keeps the map
 * drawn and docks this on the right edge above it; on a narrow screen the
 * panel takes the page. Closing it (X or Escape) leaves the map as it was.
 */
export function MapProfileHost() {
  const identityQuery = useIdentityQuery();
  const openDm = useOpenDmMutation();
  const { goChannel } = useAppNavigation();
  const width = useThreadPanelWidth();
  const { applyPatch, values } = useHistorySearchState(PROFILE_SEARCH_KEYS);
  const pubkey = values.profile;

  const handleOpenProfile = React.useCallback(
    (next: string) =>
      applyPatch({ profile: next, profileTab: null, profileView: null }),
    [applyPatch],
  );
  const handleClose = React.useCallback(
    () => applyPatch({ profile: null, profileTab: null, profileView: null }),
    [applyPatch],
  );
  const handleTab = React.useCallback(
    (tab: ProfilePanelTab, options?: { replace?: boolean }) =>
      applyPatch({ profileTab: tab === "info" ? null : tab }, options),
    [applyPatch],
  );
  const handleView = React.useCallback(
    (view: ProfilePanelView, options?: { replace?: boolean }) =>
      applyPatch({ profileView: view === "summary" ? null : view }, options),
    [applyPatch],
  );
  const handleOpenDm = React.useCallback(
    async (pubkeys: string[]) => {
      const dm = await openDm.mutateAsync({ pubkeys });
      await goChannel(dm.id);
    },
    [goChannel, openDm],
  );

  React.useEffect(() => {
    if (!pubkey) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      const target = event.target;
      // Escape belongs to an open dialog or menu, or to a field being edited.
      if (
        document.querySelector(
          '[role="dialog"][data-state="open"], [role="menu"][data-state="open"], [role="listbox"]',
        ) ||
        (target instanceof HTMLElement &&
          (target.isContentEditable ||
            target.matches("input, textarea, select")))
      ) {
        return;
      }
      event.preventDefault();
      handleClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleClose, pubkey]);

  if (!pubkey) return null;
  return (
    <div
      className="flex min-h-0 min-w-0 flex-1 flex-row justify-end overflow-hidden"
      data-testid="map-profile-host"
    >
      <UserProfilePanel
        canResetWidth={width.canReset}
        currentPubkey={identityQuery.data?.pubkey}
        onClose={handleClose}
        onOpenDm={handleOpenDm}
        onOpenProfile={handleOpenProfile}
        onResetWidth={width.onResetWidth}
        onResizeStart={width.onResizeStart}
        onTabChange={handleTab}
        onViewChange={handleView}
        pubkey={pubkey}
        tab={profilePanelTabFromSearch(values.profileTab)}
        view={profilePanelViewFromSearch(values.profileView)}
        widthPx={width.widthPx}
      />
    </div>
  );
}
