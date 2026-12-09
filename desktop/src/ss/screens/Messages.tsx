import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  Breadcrumb,
  Button,
  CardLink,
  Card,
  Dot,
  DropdownTrigger,
  FilterChip,
  HairlineRow,
  isPlainLeftClick,
  PageTitle,
  TextField,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
  useId,
  useRef,
  useState,
} from "react";
import type {
  ConversationVm,
  MessagesTabKey,
  MessagesVm,
  NoticeRow,
  ReplyVm,
  ThreadGroup,
  ThreadRow,
  ThreadVm,
} from "./Messages.vm.ts";

// admin/Messages: the chats list, the open thread with its composer, and two cards of facts. Everything is a library
// component except three arrangements only this board draws: the conversation row's inner lines, the "notice sent"
// line between messages, and the hidden label of the composer. They are built from tokens and literal layout sizes.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type MessagesScreenProps = {
  vm: MessagesVm;
  /** A tab was chosen. */
  onTab?: (tab: MessagesTabKey) => void;
  /** A chat in the list was opened. */
  onOpenThread?: (id: string) => void;
  /**
   * Send was pressed with text in the box. Called once per send, with the text as typed. Return a promise: the text
   * stays in the box until it resolves (the reply was accepted). Reject when the server refuses: the text stays, and
   * the parent shows why by setting `vm.reply` to `refused` with the server's message.
   */
  onSend?: (body: string) => Promise<void> | void;
  /** "Take over" was pressed (only drawn when `vm.canTakeOver`). */
  onTakeOver?: () => void;
  /** "Open lead" was pressed. */
  onOpenLead?: () => void;
  /** The "All campaigns" dropdown was pressed. */
  onOpenCampaigns?: () => void;
};

const TAB_ORDER: readonly MessagesTabKey[] = [
  "needsYou",
  "agentsAnswering",
  "withEntrepreneurs",
  "quiet",
];

const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const LIST: CSSProperties = {
  flex: "1 1 260px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const SIDE: CSSProperties = {
  flex: "1 1 250px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const THREAD: CSSProperties = {
  flex: "2 1 460px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const SPLIT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-8)",
};
// The board pads a chat row 12 over 14 sides; the library card link pads 12 all round, so the lines sit 2 in.
const ROW_INNER: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
  padding: "0 var(--ss-space-2)",
};
// A chat bubble. The library ChatBubble carries a visually hidden "Name said:" the copy check would read as extra
// words (known library gap), so the bubble is built here from the same tokens until that is fixed.
const BUBBLE: CSSProperties = {
  boxSizing: "content-box",
  width: "fit-content",
  maxWidth: "var(--ss-layout-admin-bubble-max-width)",
  padding: "var(--ss-space-10) var(--ss-space-14)",
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-admin-body-weight)",
  overflowWrap: "break-word",
};
const BUBBLE_ME: CSSProperties = {
  ...BUBBLE,
  alignSelf: "flex-end",
  background: "var(--ss-color-accent-tint)",
  border: "var(--ss-border-attention-tint)",
  borderRadius: "var(--ss-radius-bubble-right-admin)",
};
const BUBBLE_THEM: CSSProperties = {
  ...BUBBLE,
  alignSelf: "flex-start",
  background: "var(--ss-color-fill)",
  borderRadius: "var(--ss-radius-bubble-left-admin)",
};
const BUBBLE_SENDER: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-micro-size)",
  fontWeight: "var(--ss-type-micro-weight)",
  color: "var(--ss-color-muted)",
};
const NAME: CSSProperties = {
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const TIME: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const PREVIEW: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  lineHeight: "var(--ss-type-card-title-line-height)",
  color: "var(--ss-color-muted)",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
};
const HEAD_NAME: CSSProperties = {
  fontSize: "var(--ss-type-h2-admin-size)",
  fontWeight: "var(--ss-type-h2-admin-weight)",
};
const MESSAGES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};
const CENTRED: CSSProperties = { alignSelf: "center" };
const NOTICE: CSSProperties = {
  alignSelf: "center",
  padding: "var(--ss-space-3) var(--ss-space-12)",
  borderRadius: "var(--ss-radius-10)",
  background: "var(--ss-color-fill)",
  fontSize: "var(--ss-type-micro-size)",
  fontWeight: "var(--ss-type-micro-weight)",
  color: "var(--ss-color-muted)",
};
const COMPOSER: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-10)",
  alignItems: "center",
  paddingTop: "var(--ss-space-14)",
  borderTop: "var(--ss-border-hairline)",
};
// The board's composer label is for screen readers and sits off screen, as the board does it.
const OFFSCREEN: CSSProperties = { position: "absolute", left: -9999 };
const FACT_LABEL: CSSProperties = { color: "var(--ss-color-muted)" };
const FACT_VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};

/** A link click the screen handles itself; a Cmd or Ctrl click is left to the browser. */
function handle(action: () => void) {
  return (event: MouseEvent<HTMLElement>) => {
    if (!isPlainLeftClick(event)) return;
    event.preventDefault();
    action();
  };
}

function Conversation({
  item,
  selected,
  onOpen,
}: {
  item: ConversationVm;
  selected: boolean;
  onOpen?: (id: string) => void;
}) {
  return (
    <CardLink
      surface="admin"
      href={`#messages/${item.id}`}
      selected={selected}
      onClick={handle(() => onOpen?.(item.id))}
    >
      <div style={ROW_INNER}>
        <div style={SPLIT}>
          <span style={NAME}>{item.name}</span>
          <span style={TIME}>
            {item.time}
            {item.unread ? <Dot tone="accent" size={9} /> : null}
          </span>
        </div>
        <span style={PREVIEW}>{item.preview}</span>
        <div style={{ display: "flex" }}>
          <Badge tone="neutral">{item.owner}</Badge>
        </div>
      </div>
    </CardLink>
  );
}

/** The one line a WhatsApp notice leaves in the thread. It is a line of small text, not a bubble. */
function Notice({ row }: { row: NoticeRow }) {
  const outcome = row.outcome;
  const text =
    outcome.state === "opened"
      ? t(
          outcome.afterMinutes === 1
            ? "messages.notice.openedMinute"
            : "messages.notice.openedMinutes",
          { minutes: outcome.afterMinutes },
        )
      : t(
          outcome.forDays === 1
            ? "messages.notice.notOpenedDay"
            : "messages.notice.notOpenedDays",
          { days: outcome.forDays },
        );
  return (
    <div style={NOTICE} data-row="notice">
      {text}
    </div>
  );
}

function Row({ row }: { row: ThreadRow }) {
  if (row.kind === "notice") return <Notice row={row} />;
  return (
    <div
      style={row.from === "me" ? BUBBLE_ME : BUBBLE_THEM}
      data-row="bubble"
      data-from={row.from}
    >
      <span style={BUBBLE_SENDER}>{row.sender}</span>
      {row.text}
    </div>
  );
}

function Group({ group }: { group: ThreadGroup }) {
  return (
    <>
      <div style={CENTRED}>
        <Badge tone="neutral">
          {t(
            group.channel === "whatsapp"
              ? "messages.day.whatsapp"
              : "messages.day.app",
            { day: group.day },
          )}
        </Badge>
      </div>
      {group.rows.map((row, index) => (
        // A thread is append-only, so the position is a stable key.
        // biome-ignore lint/suspicious/noArrayIndexKey: rows have no id of their own
        <Row key={index} row={row} />
      ))}
    </>
  );
}

/**
 * The reply box. The text stays in the box until `onSend` resolves (the parent accepted the reply); if it rejects the
 * text stays, so nothing typed is lost, and the parent says why through `reply` (refused). While a send is on its way a
 * second press sends nothing. Outside the 24 hour window (`closed`) the box and Send are off and a notice says why.
 */
function Composer({
  reply,
  onSend,
}: {
  reply: ReplyVm;
  onSend?: (body: string) => Promise<void> | void;
}) {
  const [body, setBody] = useState("");
  const [sending, setSending] = useState(false);
  const latest = useRef(body);
  latest.current = body;
  const busy = useRef(false);
  const id = useId();
  const closed = reply.state === "closed";
  const canSend = body.trim() !== "" && !closed && !sending;
  const send = async () => {
    if (body.trim() === "" || closed || busy.current) return;
    const sent = body;
    busy.current = true;
    setSending(true);
    try {
      await onSend?.(sent);
      // Clear only what was sent: text typed while the send was on its way stays.
      if (latest.current === sent) setBody("");
    } catch {
      // Refused: the text stays, and the parent's `reply` says why.
    } finally {
      busy.current = false;
      setSending(false);
    }
  };
  return (
    <>
      {closed ? (
        <div style={NOTICE} data-row="notice" role="status">
          {t("messages.reply.closed")}
        </div>
      ) : null}
      <form
        style={COMPOSER}
        onSubmit={(event) => {
          event.preventDefault();
          void send();
        }}
      >
        <label htmlFor={id} style={OFFSCREEN}>
          {t("messages.composer.label")}
        </label>
        <div style={{ flex: 1, minWidth: 0 }}>
          <TextField
            id={id}
            value={body}
            onChange={setBody}
            placeholder={t("messages.composer.placeholder")}
            disabled={closed}
            error={reply.state === "refused" ? reply.message : undefined}
          />
        </div>
        <Button size="admin-40" type="submit" disabled={!canSend}>
          {t("messages.composer.send")}
        </Button>
      </form>
    </>
  );
}

function Fact({
  label,
  value,
  ruled = true,
}: {
  label: string;
  value: ReactNode;
  ruled?: boolean;
}) {
  return (
    <HairlineRow surface="admin" ruled={ruled}>
      <span style={FACT_LABEL}>{label}</span>
      <span style={FACT_VALUE}>{value}</span>
    </HairlineRow>
  );
}

function Thread({
  vm,
  thread,
  onSend,
  onTakeOver,
  onOpenLead,
}: {
  vm: MessagesVm;
  thread: ThreadVm;
  onSend?: (body: string) => Promise<void> | void;
  onTakeOver?: () => void;
  onOpenLead?: () => void;
}) {
  return (
    <div style={THREAD}>
      <Card>
        <div style={{ ...ROW, gap: "var(--ss-space-10)" }}>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: "var(--ss-space-10)",
            }}
          >
            <span style={HEAD_NAME}>{thread.name}</span>
            <Badge tone="info">{thread.stageLabel}</Badge>
          </div>
          <div style={{ display: "flex", gap: "var(--ss-space-8)" }}>
            <Button size="admin-34" variant="secondary" onClick={onOpenLead}>
              {t("messages.openLead")}
            </Button>
            {vm.canTakeOver ? (
              <Button size="admin-34" variant="secondary" onClick={onTakeOver}>
                {t("messages.takeOver")}
              </Button>
            ) : null}
          </div>
        </div>
        <div
          style={MESSAGES}
          role="log"
          aria-label={t("messages.thread", { name: thread.name })}
        >
          {thread.groups.map((group, index) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: the same day and channel can appear twice in one thread
            <Group key={index} group={group} />
          ))}
        </div>
        <Composer key={thread.id} reply={vm.reply} onSend={onSend} />
      </Card>
    </div>
  );
}

function Side({ vm, thread }: { vm: MessagesVm; thread?: ThreadVm }) {
  const facts = thread?.facts;
  return (
    <div style={SIDE}>
      {facts ? (
        <Card title={t("messages.chat.title")}>
          <div style={{ display: "flex", flexDirection: "column" }}>
            <Fact label={t("messages.chat.with")} value={facts.with} />
            <Fact label={t("messages.chat.campaign")} value={facts.campaign} />
            <Fact label={t("messages.chat.saidYes")} value={facts.saidYesOn} />
            <Fact
              label={t("messages.chat.notices")}
              value={t("messages.chat.noticesOf", {
                sent: facts.noticesToday.sent,
                cap: facts.noticesToday.cap,
              })}
            />
            <Fact
              label={t("messages.chat.lastOpened")}
              value={facts.lastOpenedApp}
              ruled={false}
            />
          </div>
        </Card>
      ) : null}
      <Card title={t("messages.notices.title")}>
        <div style={{ display: "flex", flexDirection: "column" }}>
          <Fact
            label={t("messages.notices.sentToday")}
            value={vm.notices.sentToday}
          />
          <Fact
            label={t("messages.notices.openedWithinHour")}
            value={`${vm.notices.openedWithinHourPercent}%`}
          />
          <Fact
            label={t("messages.notices.askedToStop")}
            value={vm.notices.askedToStop}
            ruled={false}
          />
        </div>
      </Card>
    </div>
  );
}

/** Messages: every chat with a business, the open thread, and how the WhatsApp notices are doing. */
export function MessagesScreen({
  vm,
  onTab,
  onOpenThread,
  onSend,
  onTakeOver,
  onOpenLead,
  onOpenCampaigns,
}: MessagesScreenProps) {
  return (
    // The board is drawn 1180 high whatever its content (the SignIn board does the same with 720), so the frame is.
    <div style={{ display: "grid", minHeight: 1180 }}>
      <AdminShell
        nav={<AdminNav active="outreach" counts={{ needs: vm.needsAPerson }} />}
      >
        <Breadcrumb
          items={[{ label: t("messages.breadcrumb"), href: "#outreach" }]}
        />
        <div style={ROW}>
          <PageTitle surface="admin">{t("messages.title")}</PageTitle>
          <DropdownTrigger onClick={() => onOpenCampaigns?.()}>
            {t("messages.allCampaigns")}
          </DropdownTrigger>
        </div>
        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: "var(--ss-space-8)",
          }}
        >
          {TAB_ORDER.map((key) => (
            <FilterChip
              key={key}
              label={t(`messages.tabs.${key}`)}
              count={vm.tabs[key]}
              selected={vm.tab === key}
              onChange={() => onTab?.(key)}
            />
          ))}
        </div>
        <div style={COLUMNS}>
          <div style={LIST}>
            {vm.conversations.map((item) => (
              <Conversation
                key={item.id}
                item={item}
                selected={item.id === vm.thread?.id}
                onOpen={onOpenThread}
              />
            ))}
          </div>
          {vm.thread ? (
            <Thread
              vm={vm}
              thread={vm.thread}
              onSend={onSend}
              onTakeOver={onTakeOver}
              onOpenLead={onOpenLead}
            />
          ) : null}
          <Side vm={vm} thread={vm.thread} />
        </div>
      </AdminShell>
    </div>
  );
}
