import { t } from "@signal-story/i18n";
import { Button, Notice } from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { AssistantHeader, ChatFrame } from "./CallBack.tsx";
import type { CallDoneVm } from "./CallDone.vm.ts";

const REPLIES: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const CARD_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
  color: "var(--ss-color-ink)",
};

export type CallDoneScreenProps = {
  vm: CallDoneVm;
  /** "Call me instead": the owner wants a phone call, not a chat answer. */
  onCallMe?: () => void;
  onSend?: (text: string) => void;
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/**
 * client/CallDone (board "Talk to us", handed off): the assistant passed the question on. The card says who will
 * answer and where. The assistant stays the header, because it is still the one who wrote the answers above.
 */
export function CallDoneScreen({
  vm,
  onCallMe,
  onSend,
  onBack,
}: CallDoneScreenProps) {
  return (
    <ChatFrame
      vm={vm}
      header={<AssistantHeader />}
      onSend={onSend}
      onBack={onBack}
      card={
        <Notice
          surface="phone"
          tone="success"
          icon="phone"
          title={t("client.call-done.handedOff.title", {
            name: vm.handedOff.firstName,
          })}
        >
          <span style={CARD_TEXT}>{t("client.call-done.handedOff.text")}</span>
        </Notice>
      }
      replies={
        <div style={REPLIES}>
          <Button
            size="phone-44"
            variant="secondary"
            onClick={() => onCallMe?.()}
          >
            {t("client.call-done.callMe")}
          </Button>
          <Button size="phone-44" variant="secondary" href={vm.websiteHref}>
            {t("client.call-done.backToWebsite")}
          </Button>
        </div>
      }
    />
  );
}
