import { t } from "@signal-story/i18n";
import {
  Button,
  OtpField,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { CodeCard, useTyped } from "./Verify.tsx";
import type { VerifyWrongVm } from "./VerifyWrong.vm.ts";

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
const CONFIRMED: CSSProperties = {
  fontSize: "var(--ss-type-phone-meta-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
  lineHeight: "normal",
  color: "var(--ss-color-success)",
};

type Channel = "whatsapp" | "email";

export type VerifyWrongScreenProps = {
  vm: VerifyWrongVm;
  /** A group got its sixth digit. The caller asks the server to check it. */
  onCodeComplete?: (channel: Channel, code: string) => void;
  /** "Send a new ... code" was pressed for the code that was refused. */
  onSendNew?: (channel: Channel) => void;
  /** Build my free preview was pressed with both codes in and none refused. */
  onBuild?: (codes: { whatsapp: string; email: string }) => void;
  /** The back arrow or "Change my number or email" was clicked: both are links to Start. */
  onChange?: (event: MouseEvent<HTMLElement>) => void;
};

/** The words under the refused code: how many tries are left, or that a new code is needed. */
function problemText(
  triesLeft: VerifyWrongScreenProps["vm"]["triesLeft"],
): string {
  if (triesLeft >= 2)
    return t("client.verify-wrong.problem.tries", { count: triesLeft });
  if (triesLeft === 1) return t("client.verify-wrong.problem.lastTry");
  return t("client.verify-wrong.problem.none");
}

/**
 * client/VerifyWrong (board "Confirm it is you", a code was refused): the same two cards as Verify. The refused code's
 * boxes are red with the tries left under them, and "Send a new ... code" is the way on. Build stays off until the
 * refused code is changed or replaced.
 */
export function VerifyWrongScreen({
  vm,
  onCodeComplete,
  onSendNew,
  onBuild,
  onChange,
}: VerifyWrongScreenProps) {
  const [whatsapp, setWhatsapp] = useTyped(vm.whatsapp.code);
  const [email, setEmail] = useTyped(vm.emailCode.code);
  // A refusal is about the digits that were sent. Once the owner edits them, the message is about old digits, so it goes.
  const refused = {
    whatsapp: vm.wrong === "whatsapp" && whatsapp === vm.whatsapp.code,
    email: vm.wrong === "email" && email === vm.emailCode.code,
  };
  const ready =
    whatsapp.length === 6 &&
    email.length === 6 &&
    !refused.whatsapp &&
    !refused.email;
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
            {t("client.verify-wrong.build")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            fullWidth
            href={vm.changeHref}
            onClick={onChange}
          >
            {t("client.verify-wrong.change")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.verify-wrong.title")}</PageTitle>
        <p style={LEDE}>{t("client.verify-wrong.intro")}</p>
      </div>
      <CodeCard
        channel="whatsapp"
        title={t("client.verify-wrong.whatsapp.title")}
        sentTo={t("client.verify-wrong.whatsapp.sentTo", { phone: vm.phone })}
        confirmed={vm.whatsapp.confirmed}
      >
        <OtpField
          ariaLabel={t("client.verify-wrong.whatsapp.title")}
          value={whatsapp}
          onChange={setWhatsapp}
          onComplete={(code) => onCodeComplete?.("whatsapp", code)}
          status={
            vm.whatsapp.confirmed
              ? "confirmed"
              : refused.whatsapp
                ? "error"
                : "default"
          }
          error={refused.whatsapp ? problemText(vm.triesLeft) : undefined}
        />
        {vm.whatsapp.confirmed ? (
          <span style={CONFIRMED}>{t("client.verify-wrong.confirmed")}</span>
        ) : null}
      </CodeCard>
      <CodeCard
        channel="email"
        title={t("client.verify-wrong.email.title")}
        sentTo={t("client.verify-wrong.email.sentTo", { email: vm.email })}
        confirmed={vm.emailCode.confirmed}
      >
        <OtpField
          ariaLabel={t("client.verify-wrong.email.title")}
          value={email}
          onChange={setEmail}
          onComplete={(code) => onCodeComplete?.("email", code)}
          status={
            vm.emailCode.confirmed
              ? "confirmed"
              : refused.email
                ? "error"
                : "default"
          }
          error={refused.email ? problemText(vm.triesLeft) : undefined}
        />
      </CodeCard>
      <Button
        size="phone-text"
        variant="ghost"
        fullWidth
        onClick={() => onSendNew?.(vm.wrong)}
      >
        {vm.wrong === "whatsapp"
          ? t("client.verify-wrong.whatsapp.again")
          : t("client.verify-wrong.email.again")}
      </Button>
    </PhoneShell>
  );
}
