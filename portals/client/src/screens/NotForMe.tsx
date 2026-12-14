import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useState } from "react";
import type {
  NotForMeReason,
  NotForMeRequest,
  NotForMeVm,
} from "./NotForMe.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
// The board's lede under this title is the larger 17 over 24 line (the phone lede role).
const LEDE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  color: "var(--ss-color-muted)",
};
// A fieldset groups the cards for assistive technology; its own border, padding and margin are taken off.
const CHOICES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 10,
  margin: 0,
  padding: 0,
  border: 0,
  minWidth: 0,
};
const NOTE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};

const REASONS: readonly { id: NotForMeReason; text: string }[] = [
  { id: "has_website", text: "hasWebsite" },
  { id: "too_expensive", text: "tooExpensive" },
  { id: "not_now", text: "notNow" },
  { id: "other", text: "other" },
];

export type NotForMeScreenProps = {
  vm: NotForMeVm;
  /** Send and stop the messages, with the reason when one is picked (none is a plain `{}`). */
  onSend?: (request: NotForMeRequest) => void;
  /** The back arrow and Go back to my website. The router calls `preventDefault()` for a plain left click and navigates. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/NotForMe: the owner says no, with a reason if they like, and the messages stop. No account, no tab bar. */
export function NotForMeScreen({ vm, onSend, onBack }: NotForMeScreenProps) {
  // The reason holds only while the view model it was made against is still the one on screen (a new `reason` from the
  // host wins). `null` in the pick is "none": the owner took their choice off.
  const [picked, setPicked] = useState<{
    base: NotForMeReason | null;
    reason: NotForMeReason | null;
  } | null>(null);
  const reason =
    picked !== null && picked.base === vm.reason ? picked.reason : vm.reason;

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
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            loading={vm.sending}
            onClick={() => onSend?.(reason === null ? {} : { reason })}
          >
            {t("client.not-for-me.send")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            href={vm.backHref}
            onClick={onBack}
          >
            {t("client.not-for-me.back")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.not-for-me.title")}</PageTitle>
        <p style={LEDE}>{t("client.not-for-me.intro")}</p>
      </div>
      <fieldset
        style={CHOICES}
        aria-label={t("client.not-for-me.reasonsLabel")}
      >
        {REASONS.map((item) => (
          <ChoiceCard
            key={item.id}
            selected={reason === item.id}
            onChange={(selected) =>
              setPicked({ base: vm.reason, reason: selected ? item.id : null })
            }
          >
            <ChoiceCardText
              title={t(`client.not-for-me.reasons.${item.text}`)}
            />
          </ChoiceCard>
        ))}
      </fieldset>
      <Panel surface="phone">
        <p style={NOTE}>{t("client.not-for-me.note")}</p>
      </Panel>
    </PhoneShell>
  );
}
