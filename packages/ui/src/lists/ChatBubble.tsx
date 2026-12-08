import { t } from "@signal-story/i18n";
import type { ReactNode } from "react";

export type ChatBubbleProps = {
  /** me: accent tint with a hairline, the sharp corner top right, sits at the end. them and agent: grey, the sharp corner top left, sits at the start. */
  from: "me" | "them" | "agent";
  /** admin: 15 over 22 text, 14 radius. phone: 16 over 23 text, 16 radius. */
  surface: "admin" | "phone";
  /** The sender's name, drawn above the text in 12/700 muted (the admin chat). Without it a screen reader still hears who spoke. */
  label?: string;
  /**
   * When it was sent, drawn under the bubble in 12 muted (the entrepreneur chat). The bubble then sits in a column
   * that is at most 280 wide and ends or starts the thread like the bubble does, so there is no width to work out.
   */
  time?: string;
  /** The machine readable form of `time` (a `time` element's `datetime`), for example "2026-12-08T09:12". */
  dateTime?: string;
  children: ReactNode;
};

/** The sender as a screen reader says it. Literal keys, so a missing translation is found by a key scan. */
function senderName(from: ChatBubbleProps["from"]): string {
  switch (from) {
    case "me":
      return t("lists.chat.me");
    case "them":
      return t("lists.chat.them");
    case "agent":
      return t("lists.chat.agent");
  }
}

/**
 * One chat message. As wide as its text up to its max width, then it wraps. It positions itself with `align-self`,
 * so put it in a flex column: mine ends up at the end, theirs at the start. The parent is the thread: give it
 * `role="log"` and a name.
 *
 * The sender is always in the text a screen reader gets, followed by a colon and a space ("You said: ..."), so the
 * name never runs into the first word of the message.
 */
export function ChatBubble({ from, surface, label, time, dateTime, children }: ChatBubbleProps) {
  const separator = `${t("lists.chat.separator")} `;
  const bubble = (
    <div className="ss-chat-bubble" data-from={from} data-surface={surface} data-column={time ? "true" : undefined}>
      {label ? (
        <span className="ss-chat-bubble__label">
          {label}
          <span className="ss-chat-bubble__sr-only">{separator}</span>
        </span>
      ) : (
        <span className="ss-chat-bubble__sr-only">
          {senderName(from)}
          {separator}
        </span>
      )}
      {children}
    </div>
  );
  if (!time) return bubble;
  return (
    <div className="ss-chat-message" data-from={from} data-surface={surface}>
      {bubble}
      <time className="ss-chat-message__time" dateTime={dateTime}>
        {time}
      </time>
    </div>
  );
}
