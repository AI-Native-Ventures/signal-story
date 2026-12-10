import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  Card,
  ChatBubble,
  isPlainLeftClick,
  Panel,
  TextArea,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useId } from "react";
import type { NeedsDetailVm, NeedsSpeaker } from "./Needs.vm.ts";

// The open item of admin/Needs: who it is, four facts, the chat so far, and the box to answer it. Controlled by Needs.tsx,
// which keeps the draft and the in-flight state so they survive this panel leaving the page while a reply is on its way.
// Library parts and tokens; the rows are layout only. Scanned by scripts/ss-screen-rules.mjs.

export type NeedsChatPanelProps = {
  detail: NeedsDetailVm;
  /** The reply as typed so far. */
  reply: string;
  onReplyChange: (text: string) => void;
  /** `false` disables "Give to an entrepreneur". */
  canGiveToEntrepreneur: boolean;
  /** Which action is on its way, if any: its button shows the ring and no other button does anything meanwhile. */
  pending: "reply" | "done" | "give" | null;
  /** The last action was refused: the panel says so, and the draft is still in the box. */
  failed: boolean;
  onSendReply: () => void;
  onDone: () => void;
  onGiveToEntrepreneur: () => void;
  /** Left out when not wired: the Call link then dials as a plain `tel:` link. */
  onCall?: () => void;
  /** Left out when not wired: the link then goes to its address. */
  onOpenLead?: () => void;
};

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
};
const WHO: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-4)",
};
const NAME_ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-10)",
};
const NAME: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-h2-admin-size)",
  lineHeight: "var(--ss-type-h2-admin-line-height)",
  fontWeight: "var(--ss-type-h2-admin-weight)",
};
const SUB: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};
const BUTTONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
};
const REPLY_BUTTONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const FACTS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const FACT_SLOT: CSSProperties = {
  flex: "1 1 130px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const FACT_VALUE: CSSProperties = {
  fontSize: "var(--ss-type-stat-sm-size)",
  lineHeight: "var(--ss-type-stat-sm-line-height)",
  fontWeight: "var(--ss-type-stat-sm-weight)",
};
const FACT_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-lh-size)",
  lineHeight: "var(--ss-type-admin-caption-lh-line-height)",
  color: "var(--ss-color-muted)",
};
const REPLY: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
// The board sets the label 8 above the box (the library field sets it 6), so the label is drawn here and the box is named
// for screen readers by the same words.
const REPLY_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const FAILED: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  fontWeight: "var(--ss-type-admin-meta-strong-weight)",
  color: "var(--ss-color-danger)",
};

const BUBBLE: Record<NeedsSpeaker, "me" | "agent" | "them"> = {
  owner: "me",
  assistant: "agent",
  admin: "them",
};

/** A click the panel handles itself; a Cmd or Ctrl click on a link is left to the browser. */
function plain(action: () => void) {
  return (event: MouseEvent<HTMLElement>) => {
    if (!isPlainLeftClick(event)) return;
    event.preventDefault();
    action();
  };
}

export function NeedsChatPanel({
  detail,
  reply,
  onReplyChange,
  canGiveToEntrepreneur,
  pending,
  failed,
  onSendReply,
  onDone,
  onGiveToEntrepreneur,
  onCall,
  onOpenLead,
}: NeedsChatPanelProps) {
  const busy = pending !== null;
  const replyId = useId();
  return (
    <Card>
      <div style={HEAD}>
        <div style={WHO}>
          <div style={NAME_ROW}>
            <h2 style={NAME}>{detail.name}</h2>
            <Badge tone={detail.tone}>{detail.kindLabel}</Badge>
          </div>
          <span style={SUB}>{detail.sub}</span>
        </div>
        <div style={BUTTONS}>
          <Button
            size="admin-34"
            variant="secondary"
            loading={pending === "give"}
            disabled={!canGiveToEntrepreneur || (busy && pending !== "give")}
            onClick={onGiveToEntrepreneur}
          >
            {t("needs.giveToEntrepreneur")}
          </Button>
          <Button
            size="admin-40"
            loading={pending === "done"}
            disabled={busy && pending !== "done"}
            onClick={onDone}
          >
            {t("needs.done")}
          </Button>
        </div>
      </div>
      <div style={FACTS}>
        {detail.facts.map((fact) => (
          <div key={fact.label} style={FACT_SLOT}>
            {/* Not StatTile: its soft tile reads the label first, this board reads the figure first. */}
            <Panel surface="admin" gap={2} fill>
              <span style={FACT_VALUE}>{fact.value}</span>
              <span style={FACT_LABEL}>{fact.label}</span>
            </Panel>
          </div>
        ))}
      </div>
      <Panel surface="admin" tone="outlined" gap={10}>
        <div
          role="log"
          aria-label={t("needs.transcript")}
          style={{
            display: "flex",
            flexDirection: "column",
            gap: "var(--ss-space-10)",
          }}
        >
          {detail.transcript.map((message, index) => (
            <ChatBubble
              // biome-ignore lint/suspicious/noArrayIndexKey: a chat is ordered and never reordered; two messages can read alike
              key={index}
              from={BUBBLE[message.from]}
              surface="admin"
              label={message.name}
            >
              {message.text}
            </ChatBubble>
          ))}
        </div>
      </Panel>
      {/* biome-ignore lint/a11y/noStaticElementInteractions: Enter in the reply box sends it; the box is the focusable control */}
      <div
        style={REPLY}
        onKeyDown={(event) => {
          if (
            event.key !== "Enter" ||
            (event.target as HTMLElement).tagName !== "TEXTAREA"
          )
            return;
          // Shift+Enter (and Ctrl, Cmd, Alt) keep their usual meaning. A plain Enter sends, and sends nothing from an empty box.
          if (
            event.shiftKey ||
            event.ctrlKey ||
            event.metaKey ||
            event.altKey ||
            event.nativeEvent.isComposing
          )
            return;
          event.preventDefault();
          if (reply.trim() !== "") onSendReply();
        }}
      >
        <label htmlFor={replyId} style={REPLY_LABEL}>
          {t("needs.replyLabel")}
        </label>
        <TextArea
          id={replyId}
          ariaLabel={t("needs.replyLabel")}
          placeholder={t("needs.replyPlaceholder")}
          rows={3}
          value={reply}
          onChange={onReplyChange}
        />
        <div style={REPLY_BUTTONS}>
          <Button
            size="admin-40"
            loading={pending === "reply"}
            // The board draws Send reply in its ready look on the empty box (the ink check refuses the library's disabled
            // look there), so an empty box is `softDisabled`: announced as disabled, sends nothing, keeps the board's look.
            // When the board is redrawn disabled, this becomes `disabled`.
            softDisabled={reply.trim() === ""}
            disabled={busy && pending !== "reply"}
            onClick={onSendReply}
          >
            {t("needs.sendReply")}
          </Button>
          <Button
            size="admin-34"
            variant="secondary"
            href={`tel:${detail.phone.replace(/\s+/g, "")}`}
            onClick={onCall ? plain(onCall) : undefined}
          >
            {t("needs.call", { phone: detail.phone })}
          </Button>
          <Button
            size="admin-34"
            variant="secondary"
            href={`#lead/${detail.leadId}`}
            onClick={onOpenLead ? plain(onOpenLead) : undefined}
          >
            {t("needs.openLead")}
          </Button>
        </div>
        {failed ? (
          <span role="alert" style={FAILED}>
            {t("needs.failed")}
          </span>
        ) : null}
      </div>
    </Card>
  );
}
