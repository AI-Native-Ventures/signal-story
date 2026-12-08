import type * as React from "react";
import { ListChecks } from "lucide-react";

import { ProfileAvatar } from "@/features/profile/ui/ProfileAvatar";
import { needsYouSummaryButtonLabel } from "@/features/cofounder/needsYouSummary";
import { GatedDestination } from "@/features/sidebar/ui/SidebarDestinationList";
import {
  SIDEBAR_DESTINATIONS,
  type SidebarDestinationContext,
} from "@/features/sidebar/ui/sidebarDestinations";
import type { SidebarDmParticipant } from "@/features/sidebar/ui/SidebarSection";
import type { Channel } from "@/shared/api/types";
import { ActivityIcon, HashIcon } from "@/shared/ui/colonyIcons";

type CollapsedDirectMessage = {
  channel: Channel;
  isActive: boolean;
  label: string;
  participants?: SidebarDmParticipant[];
  unreadCount: number;
};

type SidebarCollapsedNavProps = {
  /** The same context the expanded destination list draws from. */
  destinationContext: SidebarDestinationContext;
  directMessages: CollapsedDirectMessage[];
  homeBadgeCount: number;
  needsYouCount: number | undefined;
  isActivityActive: boolean;
  hasUnreadChannels: boolean;
  onExpand: () => void;
  onSelectChannel: (channelId: string) => void;
  onSelectNeedsYou: () => void;
  onSelectHome: () => void;
};

function CollapsedItem({
  active = false,
  ariaLabel,
  children,
  onClick,
  testId,
}: {
  active?: boolean;
  ariaLabel: string;
  children: React.ReactNode;
  onClick: () => void;
  testId?: string;
}) {
  return (
    <button
      aria-current={active ? "page" : undefined}
      aria-label={ariaLabel}
      className="colony-collapsed-item"
      data-active={active || undefined}
      data-testid={testId}
      onClick={onClick}
      title={ariaLabel}
      type="button"
    >
      {children}
    </button>
  );
}

/**
 * The collapsed sidebar: one icon per destination, a single Channels icon
 * that carries the unread dot, and the direct messages as small avatars. It
 * replaces the expanded lists while the sidebar is collapsed to its icon rail.
 * The destination icons come from `SIDEBAR_DESTINATIONS`.
 */
export function SidebarCollapsedNav({
  destinationContext,
  directMessages,
  homeBadgeCount,
  needsYouCount,
  isActivityActive,
  hasUnreadChannels,
  onExpand,
  onSelectChannel,
  onSelectNeedsYou,
  onSelectHome,
}: SidebarCollapsedNavProps) {
  return (
    <div className="colony-collapsed-nav" data-testid="sidebar-collapsed-nav">
      <CollapsedItem
        active={destinationContext.pathname === "/today/needs-you"}
        ariaLabel={needsYouSummaryButtonLabel(needsYouCount)}
        onClick={onSelectNeedsYou}
        testId="sidebar-collapsed-needs-you"
      >
        <ListChecks size={20} />
        {needsYouCount !== undefined && needsYouCount > 0 ? (
          <span
            className="colony-collapsed-badge"
            data-testid="sidebar-collapsed-needs-you-count"
          >
            {needsYouCount}
          </span>
        ) : null}
      </CollapsedItem>
      <CollapsedItem
        active={isActivityActive}
        ariaLabel={
          homeBadgeCount > 0 ? `Activity, ${homeBadgeCount} new` : "Activity"
        }
        onClick={onSelectHome}
        testId="sidebar-collapsed-activity"
      >
        <ActivityIcon size={20} />
        {homeBadgeCount > 0 ? (
          <span className="colony-collapsed-badge">
            {Math.min(homeBadgeCount, 99)}
          </span>
        ) : null}
      </CollapsedItem>
      <span aria-hidden="true" className="colony-collapsed-divider" />
      {SIDEBAR_DESTINATIONS.map((entry) => {
        const rail = entry.rail;
        if (!rail) return null;
        const Icon = rail.Icon;
        return (
          <GatedDestination feature={entry.feature} key={entry.id}>
            <CollapsedItem
              active={rail.isActive(destinationContext)}
              ariaLabel={rail.label}
              onClick={() => rail.onSelect(destinationContext)}
              testId={rail.testId}
            >
              <Icon size={20} />
            </CollapsedItem>
          </GatedDestination>
        );
      })}
      <span aria-hidden="true" className="colony-collapsed-divider" />
      <CollapsedItem
        ariaLabel={hasUnreadChannels ? "Channels, unread messages" : "Channels"}
        onClick={onExpand}
        testId="sidebar-collapsed-channels"
      >
        <HashIcon size={20} />
        {hasUnreadChannels ? <span className="colony-collapsed-dot" /> : null}
      </CollapsedItem>
      {directMessages.map(
        ({ channel, isActive, label, participants, unreadCount }) => {
          const primary = participants?.[0];
          return (
            <CollapsedItem
              active={isActive}
              ariaLabel={
                unreadCount > 0 ? `${label}, ${unreadCount} unread` : label
              }
              key={channel.id}
              onClick={() => onSelectChannel(channel.id)}
              testId={`sidebar-collapsed-dm-${channel.name}`}
            >
              <ProfileAvatar
                avatarUrl={primary?.avatarUrl ?? null}
                pubkey={primary?.pubkey}
                className="colony-collapsed-avatar"
                label={label}
                shape={primary?.isAgent ? "squircle" : "circle"}
              />
              {unreadCount > 0 ? (
                <span className="colony-collapsed-badge colony-collapsed-badge-avatar">
                  {Math.min(unreadCount, 99)}
                </span>
              ) : null}
            </CollapsedItem>
          );
        },
      )}
    </div>
  );
}
