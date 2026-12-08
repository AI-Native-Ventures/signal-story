import * as React from "react";
import { createFileRoute } from "@tanstack/react-router";

import { useAppNavigation } from "@/app/navigation/useAppNavigation";
import { useChannelsQuery } from "@/features/channels/hooks";
import { MapProfileHost } from "@/features/map-shell/MapProfileHost";
import { CompanyMapScreen } from "@/features/cofounder/ui/CompanyMapScreen";
import {
  HomeFeedRouteContent,
  validateHomeSearch,
} from "@/features/map-shell/HomeFeedRouteContent";
import { useMapShellEnabled } from "@/features/map-shell/useMapShellEnabled";
import { useMediaBreakpoint } from "@/shared/hooks/use-mobile";
import {
  consumePendingWelcomeChannel,
  WELCOME_CHANNEL_READY_EVENT,
} from "@/features/onboarding/welcome";

export const Route = createFileRoute("/")({
  validateSearch: validateHomeSearch,
  component: HomeRouteComponent,
});

function HomeRouteComponent() {
  const mapShellEnabled = useMapShellEnabled();
  const isMapCanvasNarrow = useMediaBreakpoint(701);
  const { goChannel } = useAppNavigation();
  const channelsQuery = useChannelsQuery();
  const channels = channelsQuery.data ?? [];
  const availableChannelIds = React.useMemo(
    () => new Set(channels.map((channel) => channel.id)),
    [channels],
  );
  const availableChannelIdsRef = React.useRef(availableChannelIds);
  const { filter, profile } = Route.useSearch();
  const openPendingWelcomeChannel = React.useCallback(
    (ids: ReadonlySet<string>) => {
      const welcomeChannelId = consumePendingWelcomeChannel(ids);
      if (!welcomeChannelId) return;
      void goChannel(welcomeChannelId, { replace: true });
    },
    [goChannel],
  );

  React.useEffect(() => {
    availableChannelIdsRef.current = availableChannelIds;
  }, [availableChannelIds]);

  React.useEffect(() => {
    function handleWelcomeChannelReady() {
      openPendingWelcomeChannel(availableChannelIdsRef.current);
    }

    window.addEventListener(
      WELCOME_CHANNEL_READY_EVENT,
      handleWelcomeChannelReady,
    );
    return () => {
      window.removeEventListener(
        WELCOME_CHANNEL_READY_EVENT,
        handleWelcomeChannelReady,
      );
    };
  }, [openPendingWelcomeChannel]);

  React.useEffect(() => {
    openPendingWelcomeChannel(availableChannelIds);
  }, [availableChannelIds, openPendingWelcomeChannel]);

  // In the map shell an open profile panel takes the page; the map is back
  // as soon as it closes.
  if (mapShellEnabled && profile) return <MapProfileHost />;
  if (mapShellEnabled && !isMapCanvasNarrow) return null;
  return mapShellEnabled ? (
    <CompanyMapScreen />
  ) : (
    <HomeFeedRouteContent filter={filter} />
  );
}
