import { t } from "@signal-story/i18n";
import {
  Brand,
  Button,
  ChatBubble,
  ChatInput,
  IconButton,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from "react";
import type {
  CallBackVm,
  ChatMessage,
  ChatVm,
  QuickKey,
} from "./CallBack.vm.ts";

// The thread and everything under it scroll as one column when it outgrows the screen; the title and the header stay
// put. With room to spare it draws exactly the board: a column with 16 between its blocks.
const SCROLLER: CSSProperties = {
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const THREAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const REPLIES: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const ASSISTANT_ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-10)",
};
const ASSISTANT_DISC: CSSProperties = {
  flex: "none",
  width: 36,
  height: 36,
  borderRadius: "var(--ss-radius-round)",
  background: "var(--ss-color-ink)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
};
const NAME_STACK: CSSProperties = { display: "flex", flexDirection: "column" };
const NAME: CSSProperties = {
  fontSize: "var(--ss-type-media-title-size)",
  fontWeight: "var(--ss-type-media-title-weight)",
  lineHeight: "normal",
};
const CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-bar-subtitle-size)",
  fontWeight: "var(--ss-type-phone-bar-subtitle-weight)",
  lineHeight: "normal",
  color: "var(--ss-color-muted)",
};
// The words of the newest message, for a screen reader only. Same hiding as the library's VisuallyHidden, but it
// carries the live region itself so it takes no room and adds no gap to the column.
const ANNOUNCER: CSSProperties = {
  display: "inline-block",
  position: "absolute",
  width: "1px",
  height: "1px",
  overflow: "hidden",
  clip: "rect(0, 0, 0, 0)",
  whiteSpace: "nowrap",
};

export type ChatFrameProps = {
  vm: ChatVm;
  /** Who is on the other end: the assistant or a person. Drawn under the title. */
  header: ReactNode;
  /** Anything that sits under the thread, before the buttons (the hand-off card). */
  card?: ReactNode;
  /** The buttons under the thread. */
  replies?: ReactNode;
  /** The owner sent this text. Already trimmed, never empty. */
  onSend?: (text: string) => void;
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/**
 * The newest message as a screen reader should hear it once: what someone else wrote, never the owner's own words
 * (they just typed them). Empty when the newest message is the owner's.
 */
function announcement(messages: ChatMessage[]): ChatMessage | undefined {
  const newest = messages[messages.length - 1];
  return newest !== undefined && newest.from !== "me" ? newest : undefined;
}

/**
 * The Talk to us frame all three chat screens share: top bar, title, who answers, the thread, the buttons under it and
 * the composer. The thread is a log that is not read out as a whole (`aria-live="off"`); a polite live region beside it
 * holds only the newest message, so a message that arrives is read once and the history is never read again.
 */
export function ChatFrame({
  vm,
  header,
  card,
  replies,
  onSend,
  onBack,
}: ChatFrameProps) {
  const [draft, setDraft] = useState("");
  const scroller = useRef<HTMLDivElement>(null);
  const newest = announcement(vm.messages);
  const count = vm.messages.length;
  const hasCard = card !== undefined;

  // Keep the newest message in view: a new message (or the hand-off card) scrolls the column to its end.
  // biome-ignore lint/correctness/useExhaustiveDependencies: count is the trigger, not a value the effect reads
  useEffect(() => {
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [count, hasCard]);

  function send(text: string) {
    const trimmed = text.trim();
    if (trimmed === "") return;
    onSend?.(trimmed);
    setDraft("");
  }

  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      footer={
        <StickyFooter direction="row" gap={10} align="center">
          <ChatInput
            ariaLabel={t("client.call-back.input.label")}
            placeholder={t("client.call-back.input.placeholder")}
            value={draft}
            onChange={setDraft}
            onSubmit={send}
          />
          <IconButton
            icon="send"
            label={t("client.call-back.send")}
            size="accent"
            onClick={() => send(draft)}
          />
        </StickyFooter>
      }
    >
      <PageTitle surface="phone">{t("client.call-back.title")}</PageTitle>
      {header}
      <div ref={scroller} style={SCROLLER}>
        <div
          role="log"
          aria-live="off"
          aria-label={t("client.call-back.messagesLabel")}
          style={THREAD}
        >
          {vm.messages.map((message) => (
            <ChatBubble key={message.id} from={message.from} surface="phone">
              {message.text}
            </ChatBubble>
          ))}
        </div>
        {card}
        {replies}
      </div>
      <span
        role="status"
        aria-live="polite"
        aria-atomic="true"
        style={ANNOUNCER}
      >
        {newest ? <span key={newest.id}>{newest.text}</span> : null}
      </span>
    </PhoneShell>
  );
}

/** The assistant's header: the logo on a dark disc, its name and when it answers. */
export function AssistantHeader() {
  return (
    <div style={ASSISTANT_ROW}>
      <span style={ASSISTANT_DISC}>
        <Brand wordmark={false} />
      </span>
      <span style={NAME_STACK}>
        <span style={NAME}>{t("client.call-back.assistant.name")}</span>
        <span style={CAPTION}>{t("client.call-back.assistant.caption")}</span>
      </span>
    </div>
  );
}

export type CallBackScreenProps = {
  vm: CallBackVm;
  /** A quick question was tapped. It is sent as a question by the caller; it never fills the input. */
  onQuick?: (key: QuickKey) => void;
  onSend?: (text: string) => void;
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/CallBack (board "Talk to us"): the assistant answers, with quick questions under the thread. */
export function CallBackScreen({
  vm,
  onQuick,
  onSend,
  onBack,
}: CallBackScreenProps) {
  return (
    <ChatFrame
      vm={vm}
      header={<AssistantHeader />}
      onSend={onSend}
      onBack={onBack}
      replies={
        vm.quick.length === 0 ? undefined : (
          <div style={REPLIES}>
            {vm.quick.map((key) => (
              <Button
                key={key}
                size="phone-44"
                variant="secondary"
                onClick={() => onQuick?.(key)}
              >
                {t(`client.call-back.quick.${key}`)}
              </Button>
            ))}
          </div>
        )
      }
    />
  );
}
