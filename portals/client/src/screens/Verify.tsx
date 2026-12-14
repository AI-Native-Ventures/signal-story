import { t } from "@signal-story/i18n";
import {
  Button,
  CheckBadge,
  IconTile,
  OtpField,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
  useState,
} from "react";
import type { VerifyVm } from "./Verify.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const LEDE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  fontWeight: "var(--ss-type-phone-lede-weight)",
  color: "var(--ss-color-muted)",
};
const NOTE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
  color: "var(--ss-color-muted)",
};
// The phone outlined panel is a row; a code card is one column (head, boxes, what belongs with them).
const CARD_BODY: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};
const CARD_HEAD: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const CARD_TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};
const CARD_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-media-title-size)",
  fontWeight: "var(--ss-type-media-title-weight)",
  lineHeight: "normal",
};
const CARD_SENT: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  fontWeight: "var(--ss-type-phone-caption-weight)",
  lineHeight: "normal",
  color: "var(--ss-color-muted)",
};
const CONFIRMED: CSSProperties = {
  fontSize: "var(--ss-type-phone-meta-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
  lineHeight: "normal",
  color: "var(--ss-color-success)",
};
// No library component draws a small left aligned text button (28 high, 14/600, underlined) yet, so this one is
// drawn from tokens. The library text button is 44 high at 15/600 (`--ss-phone-button-text-height`), and TextLink
// is a link (admin link tokens), so neither matches this board. It is a real button: the browser's own focus ring shows.
const AGAIN: CSSProperties = {
  alignSelf: "flex-start",
  height: 28,
  margin: 0,
  padding: 0,
  border: 0,
  background: "none",
  cursor: "pointer",
  fontFamily: "inherit",
  fontSize: "var(--ss-type-phone-meta-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
  lineHeight: "normal",
  color: "var(--ss-color-ink)",
  textDecoration: "underline",
};

export type CodeCardProps = {
  channel: "whatsapp" | "email";
  /** For example "Code from WhatsApp". */
  title: string;
  /** For example "Sent to 082 555 0142". */
  sentTo: string;
  /** Draws the green tick at the end of the head. */
  confirmed?: boolean;
  /** What goes under the head: the boxes, and whatever belongs with them. */
  children: ReactNode;
};

/** One code's card, as Verify and VerifyWrong draw it: its picture, who it was sent to, then the boxes. */
export function CodeCard({
  channel,
  title,
  sentTo,
  confirmed = false,
  children,
}: CodeCardProps) {
  return (
    <Panel surface="phone" tone="outlined">
      <div style={CARD_BODY}>
        <div style={CARD_HEAD}>
          {channel === "whatsapp" ? (
            <IconTile size={44} icon="message" />
          ) : (
            <IconTile size={44} icon="mail" />
          )}
          <span style={CARD_TEXT}>
            <span style={CARD_TITLE}>{title}</span>
            <span style={CARD_SENT}>{sentTo}</span>
          </span>
          {confirmed ? <CheckBadge size={28} decorative /> : null}
        </div>
        {children}
      </div>
    </Panel>
  );
}

/**
 * The digits typed in one group. They start from the view model's code and take a new view model's code when it
 * changes; a confirmed group is locked to the view model's code.
 */
export function useTyped(code: string): [string, (next: string) => void] {
  const [seen, setSeen] = useState(code);
  const [typed, setTyped] = useState(code);
  if (seen !== code) {
    setSeen(code);
    setTyped(code);
  }
  return [typed, setTyped];
}

export type VerifyScreenProps = {
  vm: VerifyVm;
  /** A group got its sixth digit. The caller asks the server to check it. */
  onCodeComplete?: (channel: "whatsapp" | "email", code: string) => void;
  /** "Send it again" was pressed on the email code. */
  onSendAgain?: () => void;
  /** Build my free preview was pressed with both codes in. */
  onBuild?: (codes: { whatsapp: string; email: string }) => void;
  /** The back arrow or "Change my number or email" was clicked: both are links to Start. */
  onChange?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/Verify (board "Confirm it is you"): the code from WhatsApp and the code from email, then build. */
export function VerifyScreen({
  vm,
  onCodeComplete,
  onSendAgain,
  onBuild,
  onChange,
}: VerifyScreenProps) {
  const [whatsapp, setWhatsapp] = useTyped(vm.whatsapp.code);
  const [email, setEmail] = useTyped(vm.emailCode.code);
  const ready = whatsapp.length === 6 && email.length === 6;
  return (
    <PhoneShell
      topBar={<PhoneTopBar backHref={vm.backHref} onBack={onChange} />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            disabled={!ready}
            onClick={() => {
              if (!ready) return;
              onBuild?.({ whatsapp, email });
            }}
          >
            {t("client.verify.build")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            fullWidth
            href={vm.changeHref}
            onClick={onChange}
          >
            {t("client.verify.change")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.verify.title")}</PageTitle>
        <p style={LEDE}>{t("client.verify.intro")}</p>
      </div>
      <CodeCard
        channel="whatsapp"
        title={t("client.verify.whatsapp.title")}
        sentTo={t("client.verify.whatsapp.sentTo", { phone: vm.phone })}
        confirmed={vm.whatsapp.confirmed}
      >
        <OtpField
          ariaLabel={t("client.verify.whatsapp.title")}
          value={whatsapp}
          onChange={setWhatsapp}
          onComplete={(code) => onCodeComplete?.("whatsapp", code)}
          status={vm.whatsapp.confirmed ? "confirmed" : "default"}
        />
        {vm.whatsapp.confirmed ? (
          <span style={CONFIRMED}>{t("client.verify.confirmed")}</span>
        ) : null}
      </CodeCard>
      <CodeCard
        channel="email"
        title={t("client.verify.email.title")}
        sentTo={t("client.verify.email.sentTo", { email: vm.email })}
        confirmed={vm.emailCode.confirmed}
      >
        <OtpField
          ariaLabel={t("client.verify.email.title")}
          value={email}
          onChange={setEmail}
          onComplete={(code) => onCodeComplete?.("email", code)}
          status={vm.emailCode.confirmed ? "confirmed" : "default"}
        />
        {vm.emailCode.confirmed ? (
          <span style={CONFIRMED}>{t("client.verify.confirmed")}</span>
        ) : (
          <button type="button" style={AGAIN} onClick={() => onSendAgain?.()}>
            {t("client.verify.again")}
          </button>
        )}
      </CodeCard>
      <p style={NOTE}>{t("client.verify.lasts")}</p>
    </PhoneShell>
  );
}
