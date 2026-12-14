import { t } from "@signal-story/i18n";
import {
  Button,
  Notice,
  PageTitle,
  PhoneField,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useState } from "react";
import type { StartUsedVm } from "./StartUsed.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
// The board draws a field's problem line at 14; the library draws it at 13, so this column sets the library's own
// variable for it.
const FIELDS = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
  "--ss-admin-field-text-error-message-font-size":
    "var(--ss-type-phone-caption-size)",
} as CSSProperties;
const CARD_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
  color: "var(--ss-color-ink)",
};

export type StartUsedScreenProps = {
  vm: StartUsedVm;
  /** "Send me my preview link again" was pressed. */
  onResendLink?: () => void;
  /** "It is a different business. Talk to us" was clicked: the link goes to `vm.talkHref`. */
  onTalk?: (event: MouseEvent<HTMLElement>) => void;
};

/**
 * client/StartUsed (board "Get your free preview", already used): a number or email that already has a preview. The
 * card says when, and names the business only when the server put its name in the view model (ruling 6). The owner can
 * have the link sent again, or say it is a different business and talk to us. The two codes cannot be sent from here.
 */
export function StartUsedScreen({
  vm,
  onResendLink,
  onTalk,
}: StartUsedScreenProps) {
  // What the owner has typed. It starts from the view model and takes a new view model's value when that changes.
  const [seen, setSeen] = useState({
    name: vm.businessName,
    phone: vm.phone,
    email: vm.email,
  });
  const [typed, setTyped] = useState({
    name: vm.businessName,
    phone: vm.phone,
    email: vm.email,
  });
  if (
    seen.name !== vm.businessName ||
    seen.phone !== vm.phone ||
    seen.email !== vm.email
  ) {
    const next = { name: vm.businessName, phone: vm.phone, email: vm.email };
    setSeen(next);
    setTyped(next);
  }
  const used = vm.used.businessName
    ? t("client.start-used.card.textNamed", {
        name: vm.used.businessName,
        date: vm.used.date,
      })
    : t("client.start-used.card.textDate", { date: vm.used.date });
  return (
    <PhoneShell
      topBar={<PhoneTopBar />}
      footer={
        <StickyFooter>
          <Button size="phone-56" variant="primary" disabled>
            {t("client.start-used.send")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            fullWidth
            href={vm.talkHref}
            onClick={onTalk}
          >
            {t("client.start-used.different")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.start-used.title")}</PageTitle>
      </div>
      <Notice
        surface="phone"
        tone="danger"
        title={t("client.start-used.card.title")}
      >
        <span style={CARD_TEXT}>{used}</span>
        <Button
          size="phone-56"
          variant="primary"
          onClick={() => onResendLink?.()}
        >
          {t("client.start-used.card.resend")}
        </Button>
      </Notice>
      <div style={FIELDS}>
        <PhoneField
          label={t("client.start-used.fields.businessName")}
          value={typed.name}
          onChange={(name) => setTyped((now) => ({ ...now, name }))}
        />
        <PhoneField
          label={t("client.start-used.fields.phone")}
          type="tel"
          autoComplete="tel"
          value={typed.phone}
          onChange={(phone) => setTyped((now) => ({ ...now, phone }))}
          error={t("client.start-used.problem.phone")}
        />
        <PhoneField
          label={t("client.start-used.fields.email")}
          type="email"
          autoComplete="email"
          value={typed.email}
          onChange={(email) => setTyped((now) => ({ ...now, email }))}
          error={
            vm.emailProblem ? t("client.start-used.problem.email") : undefined
          }
        />
      </div>
    </PhoneShell>
  );
}
