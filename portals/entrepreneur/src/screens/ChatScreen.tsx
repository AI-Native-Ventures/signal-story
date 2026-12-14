import { t } from "@signal-story/i18n";
import {
  Button,
  ChatBubble,
  ChatInput,
  IconButton,
  Modal,
  Notice,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
  useRef,
  useState,
} from "react";
import { type ChatVm, type QuickKind, beforeCursor } from "./Chat.vm.ts";
import { SEND_LINK_COOLDOWN_MS, useCooldown } from "./callCooldown.ts";
import {
  clock,
  dayLong,
  dayNumber,
  instant,
  sameDay,
  wallTime,
} from "./callTime.ts";

// The day and notice pills have no library look that matches (DatePill is white on white), so they take the fill, the
// badge type and space-3/space-10 padding from the tokens, as the boards draw them.
const PILL: CSSProperties = {
  alignSelf: "center",
  padding: "var(--ss-space-3) var(--ss-space-10)",
  borderRadius: "var(--ss-radius-8)",
  background: "var(--ss-color-fill)",
  fontSize: "var(--ss-type-badge-size)",
  lineHeight: "var(--ss-type-badge-line-height)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-muted)",
  textAlign: "center",
};
const THREAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
};
const OLDER: CSSProperties = { alignSelf: "center", display: "flex" };
const PILLS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const COMPOSER: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
  alignItems: "center",
};
// The board's own "Message" label for the composer, parked off screen as the board parks it. The input also carries
// it as its accessible name, so a screen reader hears it once.
const MESSAGE_LABEL: CSSProperties = {
  position: "absolute",
  left: -9999,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-input-chat-weight)",
};
const PASS_BODY: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};

export type ChatFlavour = "lead" | "client";

export type ChatScreenProps = {
  vm: ChatVm;
  /** Which pills the footer draws: the lead's two, or the client's pass and offer. */
  flavour: ChatFlavour;
  /**
   * Send was tapped with text (trimmed). Throw (or reject) to keep the text in the box and say it did not work; the
   * next tap tries again. The wiring posts POST /api/ss/team/chats/{businessId}/messages { text }.
   */
  onSendMessage?: (text: string) => Promise<void> | void;
  /** The send post is out: the send button shows its ring and ignores taps. */
  sending?: boolean;
  /** The last send did not work (the wiring's word): the screen says so and keeps the text. */
  sendFailed?: boolean;
  /**
   * A quick action pill was tapped (POST /api/ss/team/chats/{businessId}/quick { kind }). "send_link" waits 5 seconds
   * after a tap; "pass" is only ever reported from the confirm sheet. Throw to say it did not work and let the next
   * tap through at once.
   */
  onQuickAction?: (kind: QuickKind) => Promise<void> | void;
  /** "Show older messages" was tapped with the before cursor (the oldest message on screen). */
  onLoadOlder?: (before: string) => void;
  /** The older page is being fetched: the button shows its ring and ignores taps. */
  loadingOlder?: boolean;
  /** Every link to another page (back, call, offer) calls this with its address on a click. Without it they are plain links. */
  onNavigate?: (href: string, event: MouseEvent<HTMLElement>) => void;
};

type Draft = { start: string; text: string; failed: boolean };

/** ChatScreen in two flavours (entrepreneur/ChatLead, entrepreneur/ChatClient): the thread, the pills and the composer. */
export function ChatScreen({
  vm,
  flavour,
  onSendMessage,
  sending = false,
  sendFailed = false,
  onQuickAction,
  onLoadOlder,
  loadingOlder = false,
  onNavigate,
}: ChatScreenProps) {
  const go = (href: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(href, event);

  // The composer's own state, started from the view model and started over for a different business, so what is
  // typed is never carried into another owner's thread.
  const start = `${vm.businessId}|${vm.draft}`;
  const [draft, setDraft] = useState<Draft>({
    start,
    text: vm.draft,
    failed: false,
  });
  let current = draft;
  if (draft.start !== start) {
    current = { start, text: vm.draft, failed: false };
    setDraft(current);
  }

  const cooldown = useCooldown(SEND_LINK_COOLDOWN_MS);
  // The cooldown's state settles at the next render, so a second tap in the same batch would still see it open. The
  // ref closes it at once; the render after the timer (or an unlock) opens it again.
  const sendLinkOut = useRef(false);
  if (!cooldown.locked) sendLinkOut.current = false;
  const [quickFailed, setQuickFailed] = useState(false);
  // "Pass" asks first: the sheet is open only for the business it was asked about.
  const [askingFor, setAskingFor] = useState<string | null>(null);
  const askingPass = askingFor === vm.businessId;
  const [passing, setPassing] = useState(false);
  const passPosting = useRef(false);
  const [passFailed, setPassFailed] = useState(false);

  const sendPosting = useRef(false);
  const send = async (raw: string) => {
    const text = raw.trim();
    if (text === "" || sending || sendPosting.current) return;
    sendPosting.current = true;
    try {
      await onSendMessage?.(text);
      // Clear only the text that went: words typed while the post was out stay in the box.
      setDraft((d) =>
        d.text.trim() === text ? { ...d, text: "", failed: false } : d,
      );
    } catch {
      // Nothing went: the text stays in the box and the next tap sends it again.
      setDraft((d) => ({ ...d, failed: true }));
    } finally {
      sendPosting.current = false;
    }
  };

  // Ask-for-photos has no cooldown and no saving flag, so its ref is the only thing that closes it while its post
  // is out: a second tap in the same batch (or while the post is still out) posts nothing more, and the tap after
  // it settles goes through as a fresh ask.
  const askPhotosOut = useRef(false);
  const quick = async (kind: "send_link" | "ask_photos") => {
    if (kind === "send_link") {
      if (sendLinkOut.current || cooldown.locked) return;
      sendLinkOut.current = true;
      cooldown.lock();
    } else {
      if (askPhotosOut.current) return;
      askPhotosOut.current = true;
    }
    try {
      await onQuickAction?.(kind);
      setQuickFailed(false);
    } catch {
      if (kind === "send_link") {
        sendLinkOut.current = false;
        cooldown.unlock();
      }
      setQuickFailed(true);
    } finally {
      if (kind === "ask_photos") askPhotosOut.current = false;
    }
  };

  const closePass = () => {
    setAskingFor(null);
    setPassFailed(false);
  };
  const confirmPass = async () => {
    if (passPosting.current) return;
    passPosting.current = true;
    setPassing(true);
    try {
      await onQuickAction?.("pass");
      closePass();
    } catch {
      setPassFailed(true);
    } finally {
      passPosting.current = false;
      setPassing(false);
    }
  };

  const rows: ReactNode[] = [];
  let lastDay: number | null = null;
  for (const item of vm.items) {
    if (item.kind === "notice") {
      rows.push(
        <span key={item.id} style={PILL}>
          {item.text}
        </span>,
      );
      continue;
    }
    const day = dayNumber(instant(item.at));
    if (day !== lastDay) {
      lastDay = day;
      rows.push(
        <span key={`day-${item.id}`} style={PILL}>
          {sameDay(item.at, vm.now)
            ? t("entrepreneur.chat-screen.today")
            : dayLong(item.at)}
        </span>,
      );
    }
    rows.push(
      <ChatBubble
        key={item.id}
        from={item.from}
        surface="phone"
        time={clock(item.at)}
        dateTime={wallTime(item.at)}
      >
        {item.body}
      </ChatBubble>,
    );
  }

  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={go(vm.backHref)}
          title={vm.ownerName}
          subtitle={
            flavour === "lead"
              ? t("entrepreneur.chat-screen.subtitleLead", {
                  business: vm.business,
                })
              : t("entrepreneur.chat-screen.subtitleClient", {
                  business: vm.business,
                })
          }
          callHref={vm.callHref}
          onCall={go(vm.callHref)}
        />
      }
      footer={
        <StickyFooter gap={10}>
          {current.failed || sendFailed ? (
            <Notice tone="danger" surface="phone">
              {t("entrepreneur.chat-screen.sendFailed")}
            </Notice>
          ) : null}
          {quickFailed ? (
            <Notice tone="danger" surface="phone">
              {t("entrepreneur.chat-screen.quickFailed")}
            </Notice>
          ) : null}
          <div style={PILLS}>
            {flavour === "lead" ? (
              <>
                <Button
                  size="phone-44"
                  variant="secondary"
                  disabled={cooldown.locked}
                  onClick={() => void quick("send_link")}
                >
                  {t("entrepreneur.chat-screen.quickSendLink")}
                </Button>
                <Button
                  size="phone-44"
                  variant="secondary"
                  onClick={() => void quick("ask_photos")}
                >
                  {t("entrepreneur.chat-screen.quickAskPhotos")}
                </Button>
              </>
            ) : (
              <>
                <Button
                  size="phone-44"
                  variant="secondary"
                  onClick={() => {
                    setPassFailed(false);
                    setAskingFor(vm.businessId);
                  }}
                >
                  {t("entrepreneur.chat-screen.quickPass")}
                </Button>
                {vm.offerHref !== null ? (
                  <Button
                    size="phone-44"
                    variant="secondary"
                    href={vm.offerHref}
                    onClick={go(vm.offerHref ?? "")}
                  >
                    {t("entrepreneur.chat-screen.quickOfferMore")}
                  </Button>
                ) : null}
              </>
            )}
          </div>
          <div style={COMPOSER}>
            <span style={MESSAGE_LABEL}>
              {t("entrepreneur.chat-screen.message")}
            </span>
            <ChatInput
              weight="medium"
              ariaLabel={t("entrepreneur.chat-screen.message")}
              placeholder={t("entrepreneur.chat-screen.placeholder", {
                owner: vm.ownerName,
              })}
              value={current.text}
              onChange={(text) =>
                setDraft((d) => ({ ...d, text, failed: false }))
              }
              onSubmit={(text) => void send(text)}
            />
            <IconButton
              icon="chevron-right"
              size="accent"
              label={t("entrepreneur.chat-screen.send")}
              loading={sending}
              disabled={sending}
              onClick={() => void send(current.text)}
            />
          </div>
        </StickyFooter>
      }
    >
      <div
        role="log"
        aria-label={t("entrepreneur.chat-screen.threadLabel", {
          owner: vm.ownerName,
        })}
        style={THREAD}
      >
        {vm.hasOlder ? (
          <div style={OLDER}>
            <Button
              size="phone-text"
              variant="ghost"
              loading={loadingOlder}
              onClick={() => {
                const before = beforeCursor(vm.items);
                if (before !== null) onLoadOlder?.(before);
              }}
            >
              {t("entrepreneur.chat-screen.older")}
            </Button>
          </div>
        ) : null}
        {rows}
      </div>
      {flavour === "client" ? (
        <Modal
          surface="phone"
          open={askingPass}
          onClose={closePass}
          title={t("entrepreneur.chat-screen.passTitle")}
          footer={
            <>
              <Button size="phone-44" variant="secondary" onClick={closePass}>
                {t("entrepreneur.chat-screen.passCancel")}
              </Button>
              <Button
                size="phone-44"
                variant="primary"
                loading={passing}
                onClick={() => void confirmPass()}
              >
                {t("entrepreneur.chat-screen.quickPass")}
              </Button>
            </>
          }
        >
          <p style={PASS_BODY}>{t("entrepreneur.chat-screen.passBody")}</p>
          {passFailed ? (
            <Notice tone="danger" surface="phone">
              {t("entrepreneur.chat-screen.passFailed")}
            </Notice>
          ) : null}
        </Modal>
      ) : null}
    </PhoneShell>
  );
}
