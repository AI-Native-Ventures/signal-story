import { t } from "@signal-story/i18n";
import { type ReactNode, useId } from "react";
import { TextLink } from "../buttons/TextLink.tsx";
import { Badge } from "../status/Badge.tsx";

export type MessageListProps = {
  /** The name of the thread for screen readers. Defaults to "Messages". */
  label?: string;
  /** Space between the rows in px: 6 in a channel, 2 in the narrow thread column. Defaults to 6. */
  gap?: 2 | 6;
  children: ReactNode;
};

/**
 * A thread of `MessageRow`s and `MessageDay` separators, one under the other, 6 apart. It is a live log: new rows
 * are announced when they arrive.
 */
export function MessageList({ label, gap = 6, children }: MessageListProps) {
  return (
    <div className="ss-message-list" data-gap={gap} role="log" aria-label={label ?? t("lists.message.list")}>
      {children}
    </div>
  );
}

/** The day label between messages ("Today"): a neutral badge centred in the thread. */
export function MessageDay({ children }: { children: ReactNode }) {
  return (
    <div className="ss-message-day">
      <Badge tone="neutral">{children}</Badge>
    </div>
  );
}

/** A name in a message ("@Designer"): bold, in the accent ink. */
export function MessageMention({ children }: { children: ReactNode }) {
  return <span className="ss-message-mention">{children}</span>;
}

export type MessageRowProps = {
  /** The sender's picture: an `AgentPortrait` (36) or `Avatar`. The row hides it from screen readers, because the name is written beside it. */
  avatar: ReactNode;
  /** The sender's name. */
  author: string;
  /** When it was sent, as drawn ("08:20"). */
  time: string;
  /** The machine readable form of `time` (a `time` element's `datetime`), for example "2026-12-08T08:20". */
  dateTime?: string;
  /** The "Needs you" look: a peach row with an accent hairline. Say it in words too (a `status` badge): colour alone is not enough. */
  needsYou?: boolean;
  /** A `Badge` at the start of the footer ("Done", "Needs you"). */
  status?: ReactNode;
  /** Draws the replies link ("2 replies") in the footer. The link is its own stop for keyboard and screen reader. */
  replies?: { count: number; href: string };
  /** A short muted line at the end of the footer ("Designer: done, 3 minutes"). */
  note?: ReactNode;
  /** The message text. */
  children: ReactNode;
  /** More content under the text and above the footer (a question with its buttons). */
  extra?: ReactNode;
};

/**
 * One message in a channel or thread, with no bubble: a picture, the name and time, the text and a footer. It reads
 * as one article named by its author and time ("Support 08:20"); the replies link and any buttons inside it are
 * their own stops.
 */
export function MessageRow({
  avatar,
  author,
  time,
  dateTime,
  needsYou = false,
  status,
  replies,
  note,
  children,
  extra,
}: MessageRowProps) {
  const authorId = useId();
  const timeId = useId();
  const hasFooter = status !== undefined || replies !== undefined || note !== undefined;
  return (
    <article className="ss-message-row" data-needs-you={needsYou ? "true" : undefined} aria-labelledby={`${authorId} ${timeId}`}>
      <span className="ss-message-row__avatar" aria-hidden="true">
        {avatar}
      </span>
      <div className="ss-message-row__body">
        <div className="ss-message-row__head">
          <span id={authorId} className="ss-message-row__author">
            {author}
          </span>
          <time id={timeId} className="ss-message-row__time" dateTime={dateTime}>
            {time}
          </time>
        </div>
        <span className="ss-message-row__text">{children}</span>
        {extra}
        {hasFooter ? (
          <div className="ss-message-row__footer">
            {status}
            {replies ? (
              <TextLink href={replies.href}>
                {replies.count === 1
                  ? t("lists.message.replyOne", { count: replies.count })
                  : t("lists.message.replyMany", { count: replies.count })}
              </TextLink>
            ) : null}
            {note !== undefined ? <span className="ss-message-row__note">{note}</span> : null}
          </div>
        ) : null}
      </div>
    </article>
  );
}
