import { t } from "@signal-story/i18n";
import {
  AgentPortrait,
  Avatar,
  Badge,
  type BadgeTone,
  MessageMention,
  MessageRow,
} from "@signal-story/ui";
import type { ReactNode } from "react";
import {
  type Author,
  type FeedItem,
  type FeedState,
  type TextPart,
  formatFeedTime,
} from "./ChannelsScreen.vm.ts";

// One message in the channel feed: the library's MessageRow with the chip, the replies link and the muted note. The
// helpers here (the picture, the text with its @names) are shared with the thread panel.

const STATE: Record<FeedState, { tone: BadgeTone; key: string }> = {
  done: { tone: "success", key: "p6.channels.state.done" },
  building: { tone: "info", key: "p6.channels.state.building" },
  needs_you: { tone: "danger", key: "p6.channels.state.needsYou" },
  sent: { tone: "success", key: "p6.channels.state.sent" },
};

/** The sender's picture: an agent's face, or the initials of a person. */
export function authorPicture(author: Author): ReactNode {
  return author.kind === "agent" ? (
    <AgentPortrait agent={author.slug} size={36} decorative />
  ) : (
    <Avatar initials={author.initials} size={28} tone="peach" />
  );
}

/** The words of a message, each @name in the mention look. */
export function MessageText({ parts }: { parts: readonly TextPart[] }) {
  return (
    <>
      {parts.map((part, index) =>
        "mention" in part ? (
          // biome-ignore lint/suspicious/noArrayIndexKey: the parts of one message never reorder
          <MessageMention key={index}>{`@${part.mention}`}</MessageMention>
        ) : (
          // biome-ignore lint/suspicious/noArrayIndexKey: the parts of one message never reorder
          <span key={index}>{part.text}</span>
        ),
      )}
    </>
  );
}

/** The chip for a state: "Done", "Building", "Needs you", "Sent". */
export function StateChip({ state }: { state: FeedState }) {
  const { tone, key } = STATE[state];
  return <Badge tone={tone}>{t(key)}</Badge>;
}

/** One feed item. A "Needs you" item takes the peach look. */
export function FeedCard({ item }: { item: FeedItem }) {
  return (
    <MessageRow
      avatar={authorPicture(item.author)}
      author={item.author.name}
      time={formatFeedTime(item.at)}
      dateTime={item.at}
      needsYou={item.state === "needs_you"}
      status={<StateChip state={item.state} />}
      replies={
        item.replies
          ? { count: item.replies, href: `#thread/${item.id}` }
          : undefined
      }
      note={item.note}
    >
      <MessageText parts={item.parts} />
    </MessageRow>
  );
}
