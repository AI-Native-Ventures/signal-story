import * as React from "react";
import { BellOff } from "lucide-react";

import { useIsOtherSetupAgent } from "@/features/agents/useKnownAgentPubkeys";
import { OtherSetupAgentMarker } from "@/features/agents/ui/OtherSetupAgentMarker";
import { useOpenDmMutation } from "@/features/channels/hooks";
import { useFunctionSlotsQuery } from "@/features/cofounder/hooks";
import { useCommunities } from "@/features/communities/useCommunities";
import { useCompanyTeamQuery } from "@/features/company-team/teamRelay";
import { useUsersBatchQuery } from "@/features/profile/hooks";
import { useDmSidebarMetadata } from "@/features/sidebar/useDmSidebarMetadata";
import { sortDmChannelsForSidebar } from "@/features/sidebar/lib/dmSidebarSort";
import {
  sectionSortGroupKey,
  sortChannelsForSidebar,
} from "@/features/sidebar/lib/channelSortPreference";
import { useChannelSortPreference } from "@/features/sidebar/lib/useChannelSortPreference";
import { useChannelSections } from "@/features/sidebar/lib/useChannelSections";
import { useWhatsAppContactsQuery } from "@/features/whatsapp-outreach/whatsappOutreachQueries";
import type { WhatsAppContact } from "@/features/whatsapp-outreach/whatsappOutreachModels";
import type { Channel, Profile } from "@/shared/api/types";
import {
  ChatBubbleIcon,
  DirectMessageIcon,
  GroupHeading,
  HeadingPlusButton,
  RemoveIcon,
  RoomIcon,
  RoomIconGlyph,
  TeammateIcon,
} from "./ChatMenuParts";
import { buildChatsTeamRows, splitChatsTeamRows } from "./chatsMenuTeam";
import {
  ChatRowMenu,
  ChatRowMoreButton,
  RowMenuOpenContext,
  rememberRowFocus,
  takeRememberedRowFocus,
  type ChannelRowActions,
  type ChatRowMenuTarget,
} from "./ChatRowMenu";
import {
  DEFAULT_POPOVER_HOVER_OPEN_DELAY_MS,
  Popover,
  PopoverAnchor,
  PopoverContent,
  PopoverTrigger,
} from "@/shared/ui/popover";

const CUSTOMER_CHAT_LIMIT = 8;
/** The sidebar's label for the cloud mark (kept in step by the shared marker). */
const OTHER_SETUP_LABEL = "Not managed on this device";

/** A chat with exactly one other person: the sidebar marks that person's agent. */
function singleDmAgentPubkey(
  participants: Array<{ pubkey: string }> | undefined,
): string | undefined {
  return participants?.length === 1 ? participants[0].pubkey : undefined;
}
const HOVER_CLOSE_DELAY_MS = 180;

export type ChatsMenuProps = {
  channels: Channel[];
  currentPubkey?: string;
  fallbackDisplayName?: string;
  profile?: Profile;
  unreadChannelIds: ReadonlySet<string>;
  unreadChannelCounts: ReadonlyMap<string, number>;
  onOpenChannel: (channelId: string) => void;
  onOpenWhatsAppContact: (channelId: string, waId: string) => void;
  /** Mute, star and read state, shared with the rest of the app. */
  rowActions: ChannelRowActions;
  /** The "+" beside Channels: the channel browser, which also creates. */
  onBrowseChannels?: () => void;
  /** The "+" beside Chats: the new-message page. */
  onNewMessage?: () => void;
  /**
   * Take a direct chat out of the person's chats. Resolves `false` when it could not be done.
   * The chat's history is kept; it comes back when the other person writes again.
   */
  onRemoveChat?: (channelId: string) => Promise<boolean>;
};

function displayCustomerName(contact: WhatsAppContact): string {
  const name =
    contact.displayName?.trim() || contact.profileName?.trim() || contact.e164;
  const businessName = contact.businessName?.trim();
  return businessName ? `${name}, ${businessName}` : name;
}

function ChatRow({
  agentPubkey,
  channelRow = false,
  icon,
  isMuted = false,
  isUnread = false,
  label,
  menu,
  onClick,
  onRemove,
  removeTestId,
  testId,
  unread,
}: {
  /**
   * The one agent this chat is with. When it is not managed on this device the
   * row carries the sidebar's cloud mark, with the same label.
   */
  agentPubkey?: string;
  channelRow?: boolean;
  icon: React.ReactNode;
  isMuted?: boolean;
  isUnread?: boolean;
  label: string;
  /** Gives the row its mute, star and read menu (right-click, or its "more" button). */
  menu?: ChatRowMenuTarget;
  onClick: () => void;
  /** Shows a second control beside the row that takes the chat out of the list. */
  onRemove?: () => void;
  removeTestId?: string;
  testId?: string;
  unread?: number;
}) {
  const itemRef = React.useRef<HTMLDivElement>(null);
  const rowRef = React.useRef<HTMLButtonElement>(null);
  const menuChannelId = menu?.channel.id;
  React.useEffect(() => {
    if (menuChannelId && takeRememberedRowFocus(menuChannelId)) {
      rowRef.current?.focus();
    }
  }, [menuChannelId]);
  const isOtherSetupAgent = useIsOtherSetupAgent(agentPubkey);
  const accessibleName = [
    label,
    isOtherSetupAgent ? OTHER_SETUP_LABEL : null,
    unread ? `${unread} unread` : null,
    isMuted ? "muted" : null,
  ]
    .filter(Boolean)
    .join(", ");
  const row = (
    <button
      aria-label={accessibleName}
      className="map-shell-chat-row"
      data-map-shell-channel-row={channelRow ? "true" : undefined}
      data-muted={isMuted ? "true" : undefined}
      data-testid={testId}
      data-unread={isUnread ? "true" : undefined}
      onClick={onClick}
      ref={rowRef}
      type="button"
    >
      {icon}
      <span className={`map-shell-row-label${isUnread ? " is-unread" : ""}`}>
        {label}
      </span>
      {isOtherSetupAgent ? (
        <OtherSetupAgentMarker
          className="map-shell-provenance-mark"
          testId={testId ? `${testId}-provenance` : undefined}
        />
      ) : null}
      {isMuted ? (
        <BellOff aria-hidden="true" className="map-shell-muted-mark" />
      ) : null}
      {typeof unread === "number" && unread > 0 ? (
        <span aria-hidden="true" className="map-shell-count">
          {unread > 99 ? "99+" : unread}
        </span>
      ) : null}
    </button>
  );
  if (!onRemove && !menu) return row;
  // Controls side by side, never one inside another: the row opens the chat, the
  // "more" control opens its menu, the last one removes the chat. All are reached by Tab.
  const item = (
    <div
      className="map-shell-chat-item"
      data-has-menu={menu ? "true" : undefined}
      data-removable={onRemove ? "true" : undefined}
      ref={itemRef}
    >
      {row}
      {menu ? (
        <ChatRowMoreButton
          itemRef={itemRef}
          label={label}
          testId={menu.channel.id}
        />
      ) : null}
      {onRemove ? (
        <button
          aria-label={`Remove chat with ${label}`}
          className="map-shell-chat-remove"
          data-map-shell-chat-remove="true"
          data-testid={removeTestId}
          onClick={onRemove}
          title="Remove from your chats"
          type="button"
        >
          <RemoveIcon />
        </button>
      ) : null}
    </div>
  );
  if (!menu) return item;
  return (
    <ChatRowMenu
      label={label}
      onClosed={() => {
        if (rowRef.current?.isConnected) {
          rowRef.current.focus();
          return;
        }
        // The action moved the row (a star changes its group): its rebuilt
        // self takes the focus, whether it is already there or comes next.
        rememberRowFocus(menu.channel.id);
        window.requestAnimationFrame(() =>
          document
            .querySelector<HTMLElement>(`[data-testid="${testId}"]`)
            ?.focus(),
        );
      }}
      target={menu}
    >
      {item}
    </ChatRowMenu>
  );
}

function unreadCountFor(
  channel: Channel,
  unreadChannelIds: ReadonlySet<string>,
  unreadChannelCounts: ReadonlyMap<string, number>,
) {
  const count = unreadChannelCounts.get(channel.id) ?? 0;
  return unreadChannelIds.has(channel.id) ? Math.max(count, 1) : count;
}

type ChannelMenuGroup = {
  id: string;
  items: Channel[];
  label: string;
};

function useChannelMenuGroups(
  channels: Channel[],
  currentPubkey: string | undefined,
  starredChannelIds: ReadonlySet<string>,
): ChannelMenuGroup[] {
  const { activeCommunity } = useCommunities();
  const rooms = React.useMemo(
    () => channels.filter((channel) => channel.channelType !== "dm"),
    [channels],
  );
  const { sections, assignments } = useChannelSections(
    currentPubkey,
    activeCommunity?.relayUrl,
  );
  const sectionIds = React.useMemo(
    () => sections.map((section) => section.id),
    [sections],
  );
  const { sortModeFor } = useChannelSortPreference(
    currentPubkey,
    activeCommunity?.relayUrl,
    sectionIds,
  );

  return React.useMemo(() => {
    const sectionIdSet = new Set(sections.map((section) => section.id));
    const starred = sortChannelsForSidebar(
      rooms.filter((channel) => starredChannelIds.has(channel.id)),
      sortModeFor("starred"),
    );
    const bySection = sections
      .map((section) => ({
        id: section.id,
        items: sortChannelsForSidebar(
          rooms.filter(
            (channel) =>
              !starredChannelIds.has(channel.id) &&
              assignments[channel.id] === section.id,
          ),
          sortModeFor(sectionSortGroupKey(section.id)),
        ),
        label: section.name,
      }))
      .filter((group) => group.items.length > 0);
    const unassigned = sortChannelsForSidebar(
      rooms.filter((channel) => {
        if (starredChannelIds.has(channel.id)) return false;
        const sectionId = assignments[channel.id];
        return !sectionId || !sectionIdSet.has(sectionId);
      }),
      sortModeFor("channels"),
    );

    return [
      ...(starred.length > 0
        ? [{ id: "starred", items: starred, label: "Starred" }]
        : []),
      ...bySection,
      ...(unassigned.length > 0
        ? [{ id: "channels", items: unassigned, label: "Channels" }]
        : []),
    ];
  }, [assignments, rooms, sections, sortModeFor, starredChannelIds]);
}

export function ChatsMenuContent({
  channels,
  currentPubkey,
  fallbackDisplayName,
  profile,
  unreadChannelIds,
  unreadChannelCounts,
  onOpenChannel,
  onOpenWhatsAppContact,
  onRemoveChat,
  onNewMessage,
  rowActions,
}: ChatsMenuProps) {
  const { activeCommunity } = useCommunities();
  const directMessages = React.useMemo(
    () => channels.filter((channel) => channel.channelType === "dm"),
    [channels],
  );
  const rooms = React.useMemo(
    () => channels.filter((channel) => channel.channelType !== "dm"),
    [channels],
  );
  const { sections } = useChannelSections(
    currentPubkey,
    activeCommunity?.relayUrl,
  );
  const sectionIds = React.useMemo(
    () => sections.map((section) => section.id),
    [sections],
  );
  const { sortModeFor } = useChannelSortPreference(
    currentPubkey,
    activeCommunity?.relayUrl,
    sectionIds,
  );
  const { dmChannelLabels, dmParticipantsByChannelId } = useDmSidebarMetadata({
    currentPubkey,
    directMessages,
    fallbackDisplayName,
    profileDisplayName: profile?.displayName,
  });
  const sortedDms = React.useMemo(
    () =>
      sortDmChannelsForSidebar(
        directMessages,
        dmChannelLabels,
        sortModeFor("dms"),
      ),
    [directMessages, dmChannelLabels, sortModeFor],
  );
  // The team is the company's team, not only the chats that already exist.
  const teamQuery = useCompanyTeamQuery();
  const slots = useFunctionSlotsQuery(activeCommunity?.id ?? null);
  const members = teamQuery.data?.members;
  const memberPubkeys = React.useMemo(
    () => (members ?? []).map((member) => member.pubkey),
    [members],
  );
  const memberProfiles = useUsersBatchQuery(memberPubkeys).data?.profiles;
  const teamRows = React.useMemo(
    () =>
      buildChatsTeamRows({
        chats: sortedDms.map((channel) => {
          // The same "who is this chat with" the row's picture and name use.
          const others = dmParticipantsByChannelId[channel.id] ?? [];
          return {
            id: channel.id,
            partnerPubkey: others.length === 1 ? others[0].pubkey : null,
          };
        }),
        chatLabels: dmChannelLabels,
        members: members ?? [],
        slots,
        names: Object.fromEntries(
          Object.entries(memberProfiles ?? {}).map(([pubkey, profile]) => [
            pubkey.toLowerCase(),
            profile.displayName,
          ]),
        ),
        currentPubkey,
      }),
    [
      currentPubkey,
      dmChannelLabels,
      dmParticipantsByChannelId,
      memberProfiles,
      members,
      slots,
      sortedDms,
    ],
  );
  const { team: teamOnlyRows, others: otherChatRows } = React.useMemo(
    () => splitChatsTeamRows(teamRows),
    [teamRows],
  );
  const dmById = React.useMemo(
    () => new Map(directMessages.map((channel) => [channel.id, channel])),
    [directMessages],
  );
  const listRef = React.useRef<HTMLDivElement>(null);
  const [removingId, setRemovingId] = React.useState<string | null>(null);
  const [removeError, setRemoveError] = React.useState("");
  /** The chat being removed by keyboard or a focused click, and where its control sat. */
  const focusAfterRemoval = React.useRef<{
    channelId: string;
    at: number;
  } | null>(null);
  const removeControls = React.useCallback(
    () => [
      ...(listRef.current?.querySelectorAll<HTMLElement>(
        "[data-map-shell-chat-remove]",
      ) ?? []),
    ],
    [],
  );
  const removeChat = React.useCallback(
    async (channelId: string, label: string) => {
      if (!onRemoveChat || removingId) return;
      setRemovingId(channelId);
      setRemoveError("");
      const at = removeControls().indexOf(
        document.activeElement as HTMLElement,
      );
      focusAfterRemoval.current = at < 0 ? null : { channelId, at };
      let removed = false;
      try {
        removed = await onRemoveChat(channelId);
      } catch {
        removed = false;
      }
      setRemovingId(null);
      if (!removed) {
        // The chat stays, so there is no focus to hand on.
        if (focusAfterRemoval.current?.channelId === channelId) {
          focusAfterRemoval.current = null;
        }
        setRemoveError(
          `The chat with ${label} could not be removed. Try again.`,
        );
      }
    },
    [onRemoveChat, removeControls, removingId],
  );
  // The control that was pressed goes away with its row, and the row goes when the list of
  // chats is next read, not when the request returns. Hand the keyboard to the neighbour at
  // that moment; without it the keyboard falls out of the menu. Focus the person has moved
  // somewhere else in the meantime is left alone.
  React.useEffect(() => {
    const pending = focusAfterRemoval.current;
    if (!pending) return;
    if (otherChatRows.some((row) => row.channelId === pending.channelId)) {
      return;
    }
    focusAfterRemoval.current = null;
    const active = document.activeElement;
    if (active && active !== document.body) return;
    const left = removeControls();
    (left[Math.min(pending.at, left.length - 1)] ?? listRef.current)?.focus();
  }, [otherChatRows, removeControls]);
  const openDm = useOpenDmMutation();
  const [openingPubkey, setOpeningPubkey] = React.useState<string | null>(null);
  const [openError, setOpenError] = React.useState("");
  /** Start (or find) the chat with a teammate who has none yet, then show it. */
  const openTeammate = React.useCallback(
    async (pubkey: string, label: string) => {
      if (openingPubkey) return;
      setOpeningPubkey(pubkey);
      setOpenError("");
      try {
        const channel = await openDm.mutateAsync({ pubkeys: [pubkey] });
        onOpenChannel(channel.id);
      } catch {
        setOpenError(`The chat with ${label} could not be opened. Try again.`);
      } finally {
        setOpeningPubkey(null);
      }
    },
    [onOpenChannel, openDm, openingPubkey],
  );
  const customerChatChannel = rooms.find(
    (channel) => channel.name.trim().toLocaleLowerCase() === "outreach",
  );
  const contactsQuery = useWhatsAppContactsQuery(Boolean(customerChatChannel));
  const contacts = React.useMemo(
    () =>
      [...(customerChatChannel ? (contactsQuery.data ?? []) : [])].sort(
        (left, right) => {
          if (left.unanswered !== right.unanswered) {
            return left.unanswered ? -1 : 1;
          }
          return displayCustomerName(left).localeCompare(
            displayCustomerName(right),
          );
        },
      ),
    [contactsQuery.data, customerChatChannel],
  );

  const customers = (
    <section aria-labelledby="map-shell-customers-heading">
      <GroupHeading>
        <span id="map-shell-customers-heading">Customers</span>
      </GroupHeading>
      {contacts.slice(0, CUSTOMER_CHAT_LIMIT).map((contact) => (
        <ChatRow
          icon={
            <span aria-hidden="true" className="map-shell-icon-tile">
              <ChatBubbleIcon />
            </span>
          }
          isUnread={contact.unanswered}
          key={contact.waId}
          label={displayCustomerName(contact)}
          onClick={() => {
            if (customerChatChannel) {
              onOpenWhatsAppContact(customerChatChannel.id, contact.waId);
            }
          }}
          testId={`map-shell-wa-${contact.waId}`}
          unread={contact.unanswered ? 1 : undefined}
        />
      ))}
      {customerChatChannel ? (
        <ChatRow
          icon={
            <span aria-hidden="true" className="map-shell-icon-tile">
              <ChatBubbleIcon />
            </span>
          }
          label="All customer chats"
          onClick={() => onOpenWhatsAppContact(customerChatChannel.id, "")}
          testId="map-shell-all-customer-chats"
        />
      ) : null}
      {!customerChatChannel && contacts.length === 0 ? (
        <p className="map-shell-empty">Customer chats are not connected.</p>
      ) : null}
    </section>
  );

  return (
    <div className="map-shell-chats-list" ref={listRef} tabIndex={-1}>
      <section aria-labelledby="map-shell-team-heading">
        <GroupHeading
          action={
            onNewMessage ? (
              <HeadingPlusButton
                label="New message"
                onClick={onNewMessage}
                testId="map-shell-chats-plus"
              />
            ) : undefined
          }
        >
          <span id="map-shell-team-heading">Your team</span>
        </GroupHeading>
        {teamOnlyRows.map((row) => {
          if (row.kind === "member") {
            return (
              <ChatRow
                icon={
                  <TeammateIcon
                    isAgent={row.isAgent}
                    label={row.label}
                    profileAvatarUrl={
                      memberProfiles?.[row.pubkey]?.avatarUrl ?? null
                    }
                    pubkey={row.pubkey}
                  />
                }
                key={row.pubkey}
                label={row.label}
                onClick={() => void openTeammate(row.pubkey, row.label)}
                testId={`map-shell-teammate-${row.pubkey}`}
              />
            );
          }
          const channel = dmById.get(row.channelId);
          if (!channel) return null;
          const unreadCount = unreadCountFor(
            channel,
            unreadChannelIds,
            unreadChannelCounts,
          );
          return (
            <ChatRow
              agentPubkey={singleDmAgentPubkey(
                dmParticipantsByChannelId[channel.id],
              )}
              icon={
                <DirectMessageIcon
                  channel={channel}
                  currentPubkey={currentPubkey}
                  participants={dmParticipantsByChannelId[channel.id]}
                  profile={profile}
                />
              }
              isMuted={rowActions.mutedChannelIds.has(channel.id)}
              isUnread={unreadCount > 0}
              key={channel.id}
              label={row.label}
              menu={{
                actions: rowActions,
                allowStar: false,
                channel,
                hasUnread: unreadChannelIds.has(channel.id),
              }}
              onClick={() => onOpenChannel(channel.id)}
              testId={`map-shell-dm-${channel.id}`}
              unread={unreadCount}
            />
          );
        })}
        {openError ? (
          <p className="map-shell-empty" role="alert">
            {openError}
          </p>
        ) : null}
      </section>
      <hr className="map-shell-chats-divider" />
      {customers}
      {otherChatRows.length > 0 ? (
        <>
          <hr className="map-shell-chats-divider" />
          <section aria-labelledby="map-shell-other-chats-heading">
            <GroupHeading>
              <span id="map-shell-other-chats-heading">Other chats</span>
            </GroupHeading>
            {otherChatRows.map((row) => {
              const channel = dmById.get(row.channelId);
              if (!channel) return null;
              const unreadCount = unreadCountFor(
                channel,
                unreadChannelIds,
                unreadChannelCounts,
              );
              return (
                <ChatRow
                  agentPubkey={singleDmAgentPubkey(
                    dmParticipantsByChannelId[channel.id],
                  )}
                  icon={
                    <DirectMessageIcon
                      channel={channel}
                      currentPubkey={currentPubkey}
                      participants={dmParticipantsByChannelId[channel.id]}
                      profile={profile}
                    />
                  }
                  isMuted={rowActions.mutedChannelIds.has(channel.id)}
                  isUnread={unreadCount > 0}
                  key={channel.id}
                  label={row.label}
                  menu={{
                    actions: rowActions,
                    allowStar: false,
                    channel,
                    hasUnread: unreadChannelIds.has(channel.id),
                  }}
                  onClick={() => onOpenChannel(channel.id)}
                  onRemove={
                    onRemoveChat
                      ? () => void removeChat(channel.id, row.label)
                      : undefined
                  }
                  removeTestId={`map-shell-remove-chat-${channel.id}`}
                  testId={`map-shell-dm-${channel.id}`}
                  unread={unreadCount}
                />
              );
            })}
            {removeError ? (
              <p className="map-shell-empty" role="alert">
                {removeError}
              </p>
            ) : null}
          </section>
        </>
      ) : null}
    </div>
  );
}

export function ChannelsMenuContent({
  channels,
  currentPubkey,
  hideDefaultGroupHeading = false,
  onBrowseChannels,
  rowActions,
  unreadChannelIds,
  unreadChannelCounts,
  onOpenChannel,
}: Pick<
  ChatsMenuProps,
  | "channels"
  | "currentPubkey"
  | "onBrowseChannels"
  | "rowActions"
  | "unreadChannelIds"
  | "unreadChannelCounts"
  | "onOpenChannel"
> & {
  hideDefaultGroupHeading?: boolean;
}) {
  const channelGroups = useChannelMenuGroups(
    channels,
    currentPubkey,
    rowActions.starredChannelIds,
  );

  return (
    <div className="map-shell-channels-list">
      {channelGroups.length === 0 ? (
        <p className="map-shell-empty">No channels yet.</p>
      ) : (
        channelGroups.map((group) => (
          <section key={group.id}>
            {hideDefaultGroupHeading && group.id === "channels" ? null : (
              <GroupHeading
                action={
                  group.id === "channels" && onBrowseChannels ? (
                    <HeadingPlusButton
                      label="Browse channels"
                      onClick={onBrowseChannels}
                      testId="map-shell-channels-plus"
                    />
                  ) : undefined
                }
              >
                {group.label}
              </GroupHeading>
            )}
            {group.items.map((channel) => {
              const unreadCount = unreadCountFor(
                channel,
                unreadChannelIds,
                unreadChannelCounts,
              );
              return (
                <ChatRow
                  channelRow
                  icon={<RoomIcon channel={channel} />}
                  isMuted={rowActions.mutedChannelIds.has(channel.id)}
                  isUnread={unreadCount > 0}
                  key={channel.id}
                  label={channel.name}
                  menu={{
                    actions: rowActions,
                    allowStar: true,
                    channel,
                    hasUnread: unreadChannelIds.has(channel.id),
                  }}
                  onClick={() => onOpenChannel(channel.id)}
                  testId={`map-shell-channel-${channel.id}`}
                  unread={unreadCount}
                />
              );
            })}
          </section>
        ))
      )}
    </div>
  );
}

export function ChannelsMenu({
  channels,
  currentPubkey,
  onBrowseChannels,
  rowActions,
  unreadChannelIds,
  unreadChannelCounts,
  onOpenChannel,
}: ChatsMenuProps) {
  const [open, setOpen] = React.useState(false);
  const [pendingFocus, setPendingFocus] = React.useState<
    "first" | "last" | null
  >(null);
  const triggerRef = React.useRef<HTMLButtonElement>(null);
  const contentRef = React.useRef<HTMLDivElement>(null);
  const hoverOpenTimerRef = React.useRef<ReturnType<typeof setTimeout> | null>(
    null,
  );
  const hoverCloseTimerRef = React.useRef<ReturnType<typeof setTimeout> | null>(
    null,
  );
  const openedByHoverRef = React.useRef(false);
  /** A row menu is open: the popover stays, wherever the pointer went. */
  const rowMenuOpenRef = React.useRef(false);
  const setRowMenuOpen = React.useCallback((menuOpen: boolean) => {
    rowMenuOpenRef.current = menuOpen;
  }, []);
  const hasUnread = channels.some(
    (channel) =>
      channel.channelType !== "dm" && unreadChannelIds.has(channel.id),
  );

  const clearHoverOpenTimer = React.useCallback(() => {
    if (hoverOpenTimerRef.current !== null) {
      clearTimeout(hoverOpenTimerRef.current);
      hoverOpenTimerRef.current = null;
    }
  }, []);
  const clearHoverCloseTimer = React.useCallback(() => {
    if (hoverCloseTimerRef.current !== null) {
      clearTimeout(hoverCloseTimerRef.current);
      hoverCloseTimerRef.current = null;
    }
  }, []);
  const clearHoverTimers = React.useCallback(() => {
    clearHoverOpenTimer();
    clearHoverCloseTimer();
  }, [clearHoverCloseTimer, clearHoverOpenTimer]);
  const openImmediately = React.useCallback(
    (focusTarget: "first" | "last" | null = null) => {
      clearHoverTimers();
      openedByHoverRef.current = false;
      setPendingFocus(focusTarget);
      setOpen(true);
    },
    [clearHoverTimers],
  );
  const openWithDelay = React.useCallback(() => {
    clearHoverCloseTimer();
    if (open) return;
    clearHoverOpenTimer();
    hoverOpenTimerRef.current = setTimeout(() => {
      openedByHoverRef.current = true;
      setOpen(true);
    }, DEFAULT_POPOVER_HOVER_OPEN_DELAY_MS);
  }, [clearHoverCloseTimer, clearHoverOpenTimer, open]);
  const closeWithDelay = React.useCallback(() => {
    clearHoverOpenTimer();
    clearHoverCloseTimer();
    if (!open || rowMenuOpenRef.current) return;
    hoverCloseTimerRef.current = setTimeout(() => {
      openedByHoverRef.current = false;
      setOpen(false);
    }, HOVER_CLOSE_DELAY_MS);
  }, [clearHoverCloseTimer, clearHoverOpenTimer, open]);
  const closeAndReturnFocus = React.useCallback(() => {
    clearHoverTimers();
    openedByHoverRef.current = false;
    setPendingFocus(null);
    setOpen(false);
    window.requestAnimationFrame(() => triggerRef.current?.focus());
  }, [clearHoverTimers]);
  const getChannelRows = React.useCallback(
    () =>
      Array.from(
        contentRef.current?.querySelectorAll<HTMLButtonElement>(
          '[data-map-shell-channel-row="true"]',
        ) ?? [],
      ),
    [],
  );
  const moveFocus = React.useCallback(
    (direction: 1 | -1) => {
      const rows = getChannelRows();
      if (rows.length === 0) return;
      const activeElement = document.activeElement;
      const activeIndex =
        activeElement instanceof HTMLButtonElement
          ? rows.indexOf(activeElement)
          : -1;
      const nextIndex =
        activeIndex === -1
          ? direction === 1
            ? 0
            : rows.length - 1
          : (activeIndex + direction + rows.length) % rows.length;
      rows[nextIndex]?.focus();
    },
    [getChannelRows],
  );

  React.useEffect(() => () => clearHoverTimers(), [clearHoverTimers]);
  React.useEffect(() => {
    if (!open || pendingFocus === null) return;
    const animationFrame = window.requestAnimationFrame(() => {
      const rows = getChannelRows();
      const row = pendingFocus === "first" ? rows[0] : rows[rows.length - 1];
      row?.focus();
      setPendingFocus(null);
    });
    return () => window.cancelAnimationFrame(animationFrame);
  }, [getChannelRows, open, pendingFocus]);

  const handleTriggerClick = React.useCallback(() => {
    clearHoverTimers();
    if (open && openedByHoverRef.current) {
      openedByHoverRef.current = false;
      return;
    }
    openedByHoverRef.current = false;
    setOpen((current) => !current);
  }, [clearHoverTimers, open]);
  const handleTriggerKeyDown = React.useCallback(
    (event: React.KeyboardEvent<HTMLButtonElement>) => {
      if (
        event.key === "Enter" ||
        event.key === " " ||
        event.key === "Spacebar"
      ) {
        event.preventDefault();
        openImmediately("first");
        return;
      }
      if (event.key === "ArrowDown" || event.key === "ArrowRight") {
        event.preventDefault();
        openImmediately("first");
        return;
      }
      if (event.key === "ArrowUp" || event.key === "ArrowLeft") {
        event.preventDefault();
        openImmediately("last");
      }
    },
    [openImmediately],
  );
  const handleContentKeyDown = React.useCallback(
    (event: React.KeyboardEvent<HTMLDivElement>) => {
      // A row menu sits inside this popover in the React tree. Its Escape and
      // arrow keys are the menu's.
      if (
        event.target instanceof Element &&
        event.target.closest('[role="menu"]')
      ) {
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        closeAndReturnFocus();
        return;
      }
      if (event.key === "ArrowDown" || event.key === "ArrowRight") {
        event.preventDefault();
        moveFocus(1);
        return;
      }
      if (event.key === "ArrowUp" || event.key === "ArrowLeft") {
        event.preventDefault();
        moveFocus(-1);
      }
    },
    [closeAndReturnFocus, moveFocus],
  );

  return (
    <Popover
      onOpenChange={(nextOpen) => {
        clearHoverTimers();
        if (!nextOpen) {
          openedByHoverRef.current = false;
          setPendingFocus(null);
        }
        setOpen(nextOpen);
      }}
      open={open}
    >
      <PopoverAnchor asChild>
        <button
          aria-expanded={open}
          aria-haspopup="dialog"
          aria-label={hasUnread ? "Channels, unread messages" : "Channels"}
          className="map-shell-nav-button map-shell-channels-trigger"
          data-testid="map-shell-channels-button"
          onBlur={closeWithDelay}
          onClick={handleTriggerClick}
          onKeyDown={handleTriggerKeyDown}
          onMouseEnter={openWithDelay}
          onMouseLeave={closeWithDelay}
          ref={triggerRef}
          type="button"
        >
          <RoomIconGlyph />
          <span>Channels</span>
          {hasUnread ? (
            <span aria-hidden="true" className="map-shell-channel-dot" />
          ) : null}
        </button>
      </PopoverAnchor>
      <PopoverContent
        align="start"
        aria-label="Channels"
        className="map-shell-channels-popover"
        data-testid="map-shell-channels-popover"
        onEscapeKeyDown={(event) => {
          event.preventDefault();
          closeAndReturnFocus();
        }}
        onFocusCapture={clearHoverCloseTimer}
        onKeyDown={handleContentKeyDown}
        onMouseEnter={clearHoverCloseTimer}
        onMouseLeave={closeWithDelay}
        onOpenAutoFocus={(event) => event.preventDefault()}
        ref={contentRef}
        side="bottom"
        sideOffset={6}
      >
        <RowMenuOpenContext.Provider value={setRowMenuOpen}>
          <ChannelsMenuContent
            channels={channels}
            currentPubkey={currentPubkey}
            onOpenChannel={(channelId) => {
              clearHoverTimers();
              openedByHoverRef.current = false;
              setOpen(false);
              onOpenChannel(channelId);
            }}
            onBrowseChannels={
              onBrowseChannels
                ? () => {
                    clearHoverTimers();
                    openedByHoverRef.current = false;
                    setOpen(false);
                    onBrowseChannels();
                  }
                : undefined
            }
            rowActions={rowActions}
            unreadChannelCounts={unreadChannelCounts}
            unreadChannelIds={unreadChannelIds}
          />
        </RowMenuOpenContext.Provider>
      </PopoverContent>
    </Popover>
  );
}

export function ChatsMenu({
  channels,
  currentPubkey,
  fallbackDisplayName,
  profile,
  unreadChannelIds,
  unreadChannelCounts,
  onOpenChannel,
  onOpenWhatsAppContact,
  onRemoveChat,
  onNewMessage,
  rowActions,
}: ChatsMenuProps) {
  const [open, setOpen] = React.useState(false);
  const hasUnread = channels.some(
    (channel) =>
      unreadChannelIds.has(channel.id) &&
      (channel.channelType === "dm" ||
        channel.name.trim().toLocaleLowerCase() === "outreach"),
  );
  const contentProps = {
    channels,
    currentPubkey,
    fallbackDisplayName,
    profile,
    unreadChannelIds,
    unreadChannelCounts,
    onOpenChannel,
    onOpenWhatsAppContact,
    onRemoveChat,
    rowActions,
  };

  return (
    <Popover onOpenChange={setOpen} open={open}>
      <PopoverTrigger asChild>
        <button
          aria-expanded={open}
          aria-haspopup="dialog"
          aria-label={hasUnread ? "Chats, unread messages" : "Chats"}
          className="map-shell-nav-button map-shell-chats-trigger"
          data-testid="map-shell-chats-button"
          type="button"
        >
          <ChatBubbleIcon />
          <span>Chats</span>
          {hasUnread ? (
            <span aria-hidden="true" className="map-shell-chat-dot" />
          ) : null}
        </button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        aria-label="Chats"
        className="map-shell-chats-popover"
        data-testid="map-shell-chats-popover"
        onOpenAutoFocus={(event) => event.preventDefault()}
        side="bottom"
        sideOffset={6}
      >
        <ChatsMenuContent
          {...contentProps}
          onOpenChannel={(channelId) => {
            setOpen(false);
            onOpenChannel(channelId);
          }}
          onNewMessage={
            onNewMessage
              ? () => {
                  setOpen(false);
                  onNewMessage();
                }
              : undefined
          }
          onOpenWhatsAppContact={(channelId, waId) => {
            setOpen(false);
            onOpenWhatsAppContact(channelId, waId);
          }}
        />
      </PopoverContent>
    </Popover>
  );
}
