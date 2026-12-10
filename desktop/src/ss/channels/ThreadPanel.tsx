import { t } from "@signal-story/i18n";
import { Button, MessageList, MessageRow, Panel } from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import {
  type ThreadAsk,
  type ThreadVm,
  formatFeedTime,
} from "./ChannelsScreen.vm.ts";
import { Composer } from "./Composer.tsx";
import { MessageText, StateChip, authorPicture } from "./FeedCard.tsx";

// The open thread on the right of the Channels screen: its title and chip, links to the work, the messages, the open
// question with Approve and Look first, and the reply box.

const PANEL: CSSProperties = {
  flex: "2 1 340px",
  minWidth: 0,
  boxSizing: "border-box",
  borderLeft: "var(--ss-border-hairline)",
  background: "var(--ss-color-surface)",
  display: "flex",
  flexDirection: "column",
};
const HEAD: CSSProperties = {
  padding: "var(--ss-space-18) var(--ss-space-20)",
  borderBottom: "var(--ss-border-hairline)",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const TITLE_ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-10)",
};
const TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-bar-title-size)",
  fontWeight: "var(--ss-type-phone-bar-title-weight)",
};
const LINKS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const BODY: CSSProperties = {
  flex: 1,
  padding: "var(--ss-space-12) var(--ss-space-8)",
};
const FOOT: CSSProperties = {
  padding: "var(--ss-space-14) var(--ss-space-20) var(--ss-space-20)",
  borderTop: "var(--ss-border-hairline)",
};
const QUESTION: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const BUTTONS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };

export type ThreadPanelProps = {
  thread: ThreadVm;
  /**
   * "Approve" on the open question. Return a promise to keep the button locked until it settles (a rejected one unlocks
   * it, so the admin can try again); with no promise the button stays locked until the question is gone from the
   * thread, so a second click can never send the same approval twice.
   */
  onApprove?: (askId: string) => Promise<void> | void;
  /** A reply typed in the box. */
  onReply?: (text: string) => void;
};

function Ask({
  ask,
  sending,
  onApprove,
}: {
  ask: ThreadAsk;
  sending: boolean;
  onApprove: () => void;
}) {
  return (
    <Panel surface="admin" tone="outlined" gap={10}>
      <span style={QUESTION}>{ask.question}</span>
      <div style={BUTTONS}>
        <Button size="admin-40" loading={sending} onClick={onApprove}>
          {t("p6.channels.thread.approve")}
        </Button>
        <Button size="admin-34" variant="secondary" href={ask.lookHref}>
          {t("p6.channels.thread.lookFirst")}
        </Button>
      </div>
    </Panel>
  );
}

export function ThreadPanel({ thread, onApprove, onReply }: ThreadPanelProps) {
  // The question that has been sent for approval. The lock follows the question's id, so it ends when the question goes.
  const [sentFor, setSentFor] = useState<string | null>(null);

  function approve(askId: string) {
    setSentFor(askId);
    const result = onApprove?.(askId);
    if (result && typeof result.then === "function") {
      result.then(
        () => setSentFor(null),
        () => setSentFor(null),
      );
    }
  }

  return (
    <aside style={PANEL} aria-label={t("p6.channels.thread.label")}>
      <div style={HEAD}>
        <div style={TITLE_ROW}>
          <span style={TITLE}>{thread.title}</span>
          <StateChip state={thread.state} />
        </div>
        <div style={LINKS}>
          {thread.links.map((link) => (
            <Button
              key={link.href}
              size="admin-34"
              variant="secondary"
              href={link.href}
            >
              {link.label}
            </Button>
          ))}
        </div>
      </div>
      <div style={BODY}>
        <MessageList label={thread.title} gap={2}>
          {thread.messages.map((message) => (
            <MessageRow
              key={message.id}
              avatar={authorPicture(message.author)}
              author={message.author.name}
              time={formatFeedTime(message.at)}
              dateTime={message.at}
              extra={
                message.ask ? (
                  <Ask
                    ask={message.ask}
                    sending={sentFor === message.ask.id}
                    onApprove={() => approve((message.ask as ThreadAsk).id)}
                  />
                ) : undefined
              }
            >
              <MessageText parts={message.parts} />
            </MessageRow>
          ))}
        </MessageList>
      </div>
      <div style={FOOT}>
        <Composer
          placeholder={t("p6.channels.composer.threadPlaceholder")}
          onSend={onReply}
        />
      </div>
    </aside>
  );
}
