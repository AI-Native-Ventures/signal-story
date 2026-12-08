import { t } from "@signal-story/i18n";
import type { CSSProperties, ReactNode } from "react";

export type ChatBubbleProps = {
  /** me: accent tint with a hairline, the sharp corner top right, sits at the end. them and agent: grey, the sharp corner top left, sits at the start. */
  from: "me" | "them" | "agent";
  /** admin: 15 over 22 text, 14 radius. phone: 16 over 23 text, 16 radius. */
  surface: "admin" | "phone";
  /** The sender's name, drawn above the text in 12/700 muted (the admin chat). Without it a screen reader still hears who spoke. */
  label?: string;
  /** Widest the text may get, in px (the bubble is that plus its padding). Defaults to 440 admin, 290 theirs and 270 mine on the phone. */
  maxWidth?: number;
  children: ReactNode;
};

const ROOT_PX = 16;

/**
 * One chat message. As wide as its text up to its max width, then it wraps. It positions itself with `align-self`,
 * so put it in a flex column: mine ends up at the end, theirs at the start. The parent is the thread: give it
 * `role="log"` and a name.
 */
export function ChatBubble({ from, surface, label, maxWidth, children }: ChatBubbleProps) {
  const style = maxWidth === undefined ? undefined : ({ "--_max": `${maxWidth / ROOT_PX}rem` } as CSSProperties);
  return (
    <div className="ss-chat-bubble" data-from={from} data-surface={surface} style={style}>
      {label ? (
        <span className="ss-chat-bubble__label">{label}</span>
      ) : (
        <span className="ss-chat-bubble__sr-only">{t(`lists.chat.${from}`)}</span>
      )}
      {children}
    </div>
  );
}
