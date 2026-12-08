import * as React from "react";
import { MoreHorizontal } from "lucide-react";

import { ChannelContextMenuItems } from "@/features/channels/ui/ChannelContextMenu";
import type { Channel } from "@/shared/api/types";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuTrigger,
} from "@/shared/ui/context-menu";

/**
 * Lets a hover popover know a row menu is open, so it does not close under the
 * menu when the pointer ends up outside the popover.
 */
export const RowMenuOpenContext = React.createContext<(open: boolean) => void>(
  () => {},
);

/**
 * A starred channel changes group, so its row is rebuilt and the focus handed
 * back to the old row is lost. The row that was focused is remembered for a
 * moment so the rebuilt one can take the focus.
 */
let pendingRowFocus: { id: string; at: number } | null = null;

export function rememberRowFocus(id: string) {
  pendingRowFocus = { id, at: Date.now() };
}

/** Called when a row appears: it takes the focus it was just handed back to. */
export function takeRememberedRowFocus(id: string): boolean {
  const pending = pendingRowFocus;
  if (!pending || pending.id !== id || Date.now() - pending.at > 1_000) {
    return false;
  }
  pendingRowFocus = null;
  const active = document.activeElement;
  return !active || active === document.body;
}

/** What the row menu of a chat or channel can do. All of it is the sidebar's own state. */
export type ChannelRowActions = {
  mutedChannelIds: ReadonlySet<string>;
  starredChannelIds: ReadonlySet<string>;
  onMuteChannel: (channelId: string) => void;
  onUnmuteChannel: (channelId: string) => void;
  onStarChannel: (channelId: string) => void;
  onUnstarChannel: (channelId: string) => void;
  onMarkChannelRead: (
    channelId: string,
    lastMessageAt: string | null | undefined,
  ) => void;
  onMarkChannelUnread: (channelId: string) => void;
};

export type ChatRowMenuTarget = {
  actions: ChannelRowActions;
  /** Starring is for channels; a chat is muted and marked, not starred. */
  allowStar: boolean;
  channel: Channel;
  hasUnread: boolean;
};

/**
 * Wraps a row item so its menu opens by right-click, or by the item's
 * `ChatRowMoreButton`. The menu is the sidebar's own channel menu without its
 * Copy and section items.
 */
export function ChatRowMenu({
  children,
  label,
  onClosed,
  target,
}: {
  children: React.ReactNode;
  label: string;
  /** The menu closed by keyboard or choice: hand focus back to the row. */
  onClosed: () => void;
  target: ChatRowMenuTarget;
}) {
  const { actions, allowStar, channel, hasUnread } = target;
  const setMenuOpen = React.useContext(RowMenuOpenContext);
  return (
    <ContextMenu onOpenChange={setMenuOpen}>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
      <ContextMenuContent
        aria-label={`Actions for ${label}`}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          onClosed();
        }}
      >
        <ChannelContextMenuItems
          channel={channel}
          hasUnread={hasUnread}
          hideCopy
          isMuted={actions.mutedChannelIds.has(channel.id)}
          isStarred={actions.starredChannelIds.has(channel.id)}
          onMarkChannelRead={actions.onMarkChannelRead}
          onMarkChannelUnread={actions.onMarkChannelUnread}
          onMuteChannel={actions.onMuteChannel}
          onStarChannel={allowStar ? actions.onStarChannel : undefined}
          onUnmuteChannel={actions.onUnmuteChannel}
          onUnstarChannel={allowStar ? actions.onUnstarChannel : undefined}
        />
      </ContextMenuContent>
    </ContextMenu>
  );
}

/**
 * The visible way to the menu for hover and keyboard. It asks the row for the
 * same context menu a right-click opens, anchored under the button.
 */
export function ChatRowMoreButton({
  itemRef,
  label,
  testId,
}: {
  itemRef: React.RefObject<HTMLDivElement | null>;
  label: string;
  testId: string;
}) {
  const buttonRef = React.useRef<HTMLButtonElement>(null);
  return (
    <button
      aria-haspopup="menu"
      aria-label={`More actions for ${label}`}
      className="map-shell-chat-more"
      data-map-shell-chat-more="true"
      data-testid={`map-shell-row-more-${testId}`}
      onClick={(event) => {
        event.stopPropagation();
        const rect = buttonRef.current?.getBoundingClientRect();
        itemRef.current?.dispatchEvent(
          new MouseEvent("contextmenu", {
            bubbles: true,
            cancelable: true,
            clientX: rect ? rect.left : 0,
            clientY: rect ? rect.bottom : 0,
          }),
        );
      }}
      ref={buttonRef}
      type="button"
    >
      <MoreHorizontal aria-hidden="true" />
    </button>
  );
}
