import { t } from "@signal-story/i18n";
import { Badge, Button, ChatBubble, TextField } from "@signal-story/ui";
import {
  type CSSProperties,
  type KeyboardEvent,
  useId,
  useRef,
  useState,
} from "react";
import type { TalkPanelVm } from "./TalkScreen.vm.ts";

// The conversation without a frame: the thread, the quick answers the agent offers, and the composer. Task 57 mounts it inside
// the Campaign Conversation tab, so it draws no card of its own. While the agent has not answered, Send shows the library's
// loading ring and a quiet "Thinking" line ends the thread. A message that cannot be sent comes back into the field. An empty field sends nothing.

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
  /** A quick answer was pressed, with its words. */
  onQuickAnswer?: (answer: string) => void;
};

export function TalkPanel({ vm, onSend, onQuickAnswer }: TalkPanelProps) {
  const [text, setText] = useState("");
  const [failed, setFailed] = useState(false);
  const inFlight = useRef(false);
  const fieldId = useId();
  const last = vm.messages[vm.messages.length - 1];
  const quick =
    !vm.pending && last?.from === "agent" ? (last.quickAnswers ?? []) : [];
  const field = useRef<HTMLDivElement>(null);

  const send = async () => {
    const message = text.trim();
    if (vm.pending || inFlight.current) return;
    // The board draws Send in its ready look on an empty field, so nothing greys it. Pressing it then sends nothing and
    // puts the person back in the field.
    if (message.length === 0) {
      field.current?.querySelector("input")?.focus();
      return;
    }
    inFlight.current = true;
    setFailed(false);
    setText("");
    try {
      await onSend?.(message);
    } catch {
      // Nothing was sent: the words go back, unless the person has already started something else.
      setText((current) => (current.length === 0 ? message : current));
      setFailed(true);
    } finally {
      inFlight.current = false;
    }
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
    void send();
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
        {vm.pending ? (
          <span role="status" style={QUIET}>
            {t("p6.agentTalk.thinking")}
          </span>
        ) : null}
      </div>
      {quick.length > 0 ? (
        // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw
        <div role="group" aria-label={t("p6.agentTalk.quick")} style={QUICK}>
          {quick.map((answer) => (
            <Button
              key={answer}
              size="admin-34"
              variant="secondary"
              onClick={() => onQuickAnswer?.(answer)}
            >
              {answer}
            </Button>
          ))}
        </div>
      ) : null}
      {failed ? (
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
            onChange={(value) => {
              setText(value);
              setFailed(false);
            }}
          />
        </div>
        <Button
          size="admin-40"
          variant="primary"
          loading={vm.pending}
          onClick={() => void send()}
        >
          {t("p6.agentTalk.send")}
        </Button>
      </div>
    </div>
  );
}
