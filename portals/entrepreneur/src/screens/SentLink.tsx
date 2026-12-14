import { t } from "@signal-story/i18n";
import {
  Button,
  CheckBadge,
  Notice,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StepMarker,
  StickyFooter,
  TopBarActions,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useRef } from "react";
import { formatRand } from "./callMoney.ts";
import { SEND_LINK_COOLDOWN_MS, useCooldown } from "./callCooldown.ts";
import { SUBTITLE } from "./callStyles.ts";
import { clock } from "./callTime.ts";
import type { SentLinkVm } from "./SentLink.vm.ts";

const HEAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-4)",
};
// The message as it went. The library's chat bubble stops at 290 wide and this board's is 300, which wraps the text on
// other words, so it is drawn from the bubble's own tokens: the grey fill, the sharp top left corner, 16 over 23 text.
const BUBBLE: CSSProperties = {
  alignSelf: "flex-start",
  maxWidth: 300,
  padding: "var(--ss-space-10) var(--ss-space-14)",
  borderRadius: "var(--ss-radius-bubble-left-phone)",
  background: "var(--ss-color-fill)",
  fontSize: "var(--ss-type-phone-bubble-size)",
  lineHeight: "var(--ss-type-phone-bubble-line-height)",
};
const STEPS: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-18)",
};
const STEP: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-14)",
};
// The done tick is 28 across, the other two markers 32: its 2 each side keeps the three on one line.
const DONE_MARK: CSSProperties = {
  display: "flex",
  margin: "0 var(--ss-space-2)",
};
const STEP_TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};
const STEP_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  lineHeight: "var(--ss-type-phone-item-title-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const STEP_TITLE_LATER: CSSProperties = {
  ...STEP_TITLE,
  fontWeight: "var(--ss-type-phone-meta-weight)",
};
const STEP_DETAIL: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};

export type SentLinkScreenProps = {
  vm: SentLinkVm;
  /**
   * "Send the link again" was tapped: post the quick action (POST /api/ss/team/chats/{businessId}/quick { kind: "send_link" }).
   * One call per tap, and none for 5 seconds after it. Return a promise (or throw) so a failed post lets the next tap through.
   */
  onResend?: () => Promise<void> | void;
  /** The post is out: the resend button shows its ring and ignores taps. */
  resending?: boolean;
  /** The resend did not work: the screen says so. */
  resendFailed?: boolean;
  /** Every link to another page (back, alerts, account, my calls) calls this with its address on a click. Without it they are plain links. */
  onNavigate?: (href: string, event: MouseEvent<HTMLElement>) => void;
  /** The help icon: open the help sheet for this screen. Without it the icon is a link to `?help`. */
  onHelp?: (event: MouseEvent<HTMLElement>) => void;
};

/** entrepreneur/SentLink: the link went to the owner, the message as sent, and the three steps that follow. */
export function SentLinkScreen({
  vm,
  onResend,
  resending = false,
  resendFailed = false,
  onNavigate,
  onHelp,
}: SentLinkScreenProps) {
  const go = (href: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(href, event);
  const cooldown = useCooldown(SEND_LINK_COOLDOWN_MS);
  // The cooldown's state settles at the next render, so a second tap in the same batch would still see it open. The
  // ref closes it at once; the render after the timer (or an unlock) opens it again.
  const resendOut = useRef(false);
  if (!cooldown.locked && !resending) resendOut.current = false;
  const resend = async () => {
    if (resendOut.current || cooldown.locked || resending) return;
    resendOut.current = true;
    cooldown.lock();
    try {
      await onResend?.();
    } catch {
      // Nothing was sent, so there is nothing to wait for: the next tap tries again.
      resendOut.current = false;
      cooldown.unlock();
    }
  };
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={go(vm.backHref)}
          wordmark={false}
          end={
            <TopBarActions
              helpHref="?help"
              alertsHref="/alerts"
              accountHref="/me"
              unread={vm.unread}
              initials={vm.initials}
              onHelp={onHelp}
              onAlerts={go("/alerts")}
              onAccount={go("/me")}
            />
          }
        />
      }
      footer={
        <StickyFooter>
          {resendFailed ? (
            <Notice tone="danger" surface="phone">
              {t("entrepreneur.sent-link.resendFailed")}
            </Notice>
          ) : null}
          <Button
            size="phone-56"
            variant="primary"
            href={vm.callsHref}
            onClick={go(vm.callsHref)}
          >
            {t("entrepreneur.sent-link.back")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            loading={resending}
            disabled={cooldown.locked}
            onClick={resend}
          >
            {t("entrepreneur.sent-link.resend")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={HEAD}>
        <PageTitle surface="phone">
          {t("entrepreneur.sent-link.title", { owner: vm.ownerName })}
        </PageTitle>
        <p style={SUBTITLE}>
          {t("entrepreneur.sent-link.subtitle", { time: clock(vm.sentAt) })}
        </p>
      </div>
      <div style={BUBBLE}>
        {vm.message.text} <b>{vm.message.linkLabel}</b>
      </div>
      <ol style={STEPS}>
        <li style={STEP}>
          <span style={DONE_MARK}>
            <CheckBadge size={28} />
          </span>
          <span style={STEP_TEXT}>
            <span style={STEP_TITLE}>
              {t("entrepreneur.sent-link.steps.sent.title")}
            </span>
            <span style={STEP_DETAIL}>
              {t("entrepreneur.sent-link.steps.sent.detail")}
            </span>
          </span>
        </li>
        <li style={STEP}>
          <StepMarker state="current" n={2} surface="phone" />
          <span style={STEP_TEXT}>
            <span style={STEP_TITLE}>
              {t("entrepreneur.sent-link.steps.pays.title")}
            </span>
            <span style={STEP_DETAIL}>
              {t("entrepreneur.sent-link.steps.pays.detail")}
            </span>
          </span>
        </li>
        <li style={STEP}>
          <StepMarker state="todo" n={3} surface="phone" />
          <span style={STEP_TEXT}>
            <span style={STEP_TITLE_LATER}>
              {t("entrepreneur.sent-link.steps.earn.title", {
                amount: formatRand(vm.earnCents),
              })}
            </span>
            <span style={STEP_DETAIL}>
              {t("entrepreneur.sent-link.steps.earn.detail")}
            </span>
          </span>
        </li>
      </ol>
    </PhoneShell>
  );
}
