import { t } from "@signal-story/i18n";
import { Badge, Button, ChatBubble, TextField } from "@signal-story/ui";
import {
  type CSSProperties,
  type KeyboardEvent,
  useId,
  useRef,
  useState,
} from "react";
import { useGuardedAction } from "../../shared/useGuardedAction.ts";
import type { TalkPanelVm } from "./TalkScreen.vm.ts";

// The conversation without a frame: the thread, the quick answers the agent offers, and the composer. Task 57 mounts it inside
// the Campaign Conversation tab, so it draws no card of its own. While the agent has not answered, Send shows the library's
// loading ring and a quiet "Thinking" line ends the thread. Sending and the quick answers share one guarded action: one goes at a time, and a refusal says so and, for words typed in the field,
// puts them back ahead of anything typed since. An empty field sends nothing.

const PANEL: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-12)",
};
const THREAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};
const QUICK: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const COMPOSER: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-10)",
  paddingTop: "var(--ss-space-14)",
  borderTop: "1px solid var(--ss-color-hairline)",
};
const FIELD: CSSProperties = { flex: 1, minWidth: 0 };
// The board draws the field's label off the page (a label for the field, 14 bold, 9999 to the left): it is read, never seen.
const OFF_PAGE: CSSProperties = {
  position: "absolute",
  left: "-9999px",
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const QUIET: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  fontWeight: "var(--ss-type-admin-meta-weight)",
  color: "var(--ss-color-muted)",
};
const FAILED: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  fontWeight: "var(--ss-type-admin-meta-strong-weight)",
  color: "var(--ss-color-danger)",
};

export type TalkPanelProps = {
  vm: TalkPanelVm;
  /** Send was pressed, or Enter in the field, with the text (trimmed, never empty). A rejection puts the text back and says so. */
  onSend?: (text: string) => Promise<void> | void;
  /** A quick answer was pressed, with its words. Goes through the same guard as Send: a second press while it is on its way does nothing, and a rejection says so. */
  onQuickAnswer?: (answer: string) => Promise<void> | void;
};

export function TalkPanel({ vm, onSend, onQuickAnswer }: TalkPanelProps) {
  const [text, setText] = useState("");
  const field = useRef<HTMLDivElement>(null);
  const fieldId = useId();
  const last = vm.messages[vm.messages.length - 1];
  const quick =
    !vm.pending && last?.from === "agent" ? (last.quickAnswers ?? []) : [];

  // One action for both ways of saying something, so the two can never be on their way at once.
  const deliver = useGuardedAction(
    async (kind: "send" | "quick", words: string) => {
      if (kind === "quick") {
        await onQuickAnswer?.(words);
        return;
      }
      try {
        await onSend?.(words);
      } catch (error) {
        // Nothing was sent: the words come back ahead of anything typed since.
        setText((current) =>
          current.length === 0 ? words : `${words} ${current}`,
        );
        throw error;
      }
    },
    "Send a message",
  );

  const send = () => {
    const message = text.trim();
    if (vm.pending || deliver.pending) return;
    // The board draws Send in its ready look on an empty field, so nothing greys it. Pressing it then sends nothing and
    // puts the person back in the field.
    if (message.length === 0) {
      field.current?.querySelector("input")?.focus();
      return;
    }
    setText("");
    deliver.run("send", message);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (
      event.key !== "Enter" ||
      event.shiftKey ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.nativeEvent.isComposing
    )
      return;
    event.preventDefault();
    send();
  };

  return (
    <div style={PANEL}>
      {vm.scope === undefined ? null : (
        <div>
          <Badge tone="neutral">{vm.scope.label}</Badge>
        </div>
      )}
      <div
        role="log"
        aria-label={t("p6.agentTalk.thread", { name: vm.agent.name })}
        style={THREAD}
      >
        {vm.messages.map((message, index) => (
          <ChatBubble
            // The thread only grows at the end, so the position is the identity.
            // biome-ignore lint/suspicious/noArrayIndexKey: append-only thread
            key={index}
            from={message.from === "you" ? "me" : "agent"}
            surface="admin"
            label={
              message.from === "you" ? t("p6.agentTalk.you") : vm.agent.name
            }
          >
            {message.text}
          </ChatBubble>
        ))}
      </div>
      {vm.pending ? (
        // Outside the log, which is itself a live region: inside it the line would be announced twice.
        <span role="status" style={QUIET}>
          {t("p6.agentTalk.thinking")}
        </span>
      ) : null}
      {quick.length > 0 ? (
        // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw
        <div role="group" aria-label={t("p6.agentTalk.quick")} style={QUICK}>
          {quick.map((answer) => (
            <Button
              key={answer}
              size="admin-34"
              variant="secondary"
              disabled={deliver.pending}
              onClick={() => deliver.run("quick", answer)}
            >
              {answer}
            </Button>
          ))}
        </div>
      ) : null}
      {deliver.failed ? (
        <span role="alert" style={FAILED}>
          {t("p6.agentTalk.actionFailed")}
        </span>
      ) : null}
      <div style={COMPOSER}>
        {/* biome-ignore lint/a11y/noStaticElementInteractions: Enter in the field sends, caught here so the field stays the library's */}
        <div ref={field} style={FIELD} onKeyDown={onKeyDown}>
          <label htmlFor={fieldId} style={OFF_PAGE}>
            {t("p6.agentTalk.message")}
          </label>
          <TextField
            id={fieldId}
            placeholder={t("p6.agentTalk.placeholder", {
              name: vm.agent.name,
            })}
            value={text}
            onChange={setText}
          />
        </div>
        <Button
          size="admin-40"
          variant="primary"
          loading={vm.pending || deliver.pending}
          onClick={send}
        >
          {t("p6.agentTalk.send")}
        </Button>
      </div>
    </div>
  );
}
