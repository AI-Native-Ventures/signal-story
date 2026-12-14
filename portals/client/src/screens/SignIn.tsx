import { t } from "@signal-story/i18n";
import {
  Button,
  PageTitle,
  PhoneField,
  PhoneShell,
  PhoneTopBar,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import type { SignInVm } from "./SignIn.vm.ts";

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
// The board draws 8 between the label and the field; the library field draws 6, so the label is drawn here.
const FIELD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const FIELD_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-item-size)",
  lineHeight: "var(--ss-type-admin-item-line-height)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const NOTE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
  color: "var(--ss-color-muted)",
};

export type SignInScreenProps = {
  vm: SignInVm;
  /** Send my code was pressed (or Enter in the field) with a number. The text is trimmed and never empty. */
  onSend?: (phone: string) => void;
};

/** client/SignIn (board "Welcome back."): the WhatsApp number and a code on its way. No password. */
export function SignInScreen({ vm, onSend }: SignInScreenProps) {
  // What the owner has typed. It starts from the view model and takes a new view model's number when that changes.
  const [seen, setSeen] = useState(vm.phone);
  const [typed, setTyped] = useState(vm.phone);
  if (seen !== vm.phone) {
    setSeen(vm.phone);
    setTyped(vm.phone);
  }
  const fieldId = useId();
  const phone = typed.trim();
  const send = () => {
    if (phone !== "") onSend?.(phone);
  };
  return (
    <PhoneShell topBar={<PhoneTopBar />}>
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.sign-in.title")}</PageTitle>
        <p style={LEDE}>{t("client.sign-in.intro")}</p>
      </div>
      <div style={FIELD}>
        <label htmlFor={fieldId} style={FIELD_LABEL}>
          {t("client.sign-in.label")}
        </label>
        <PhoneField
          id={fieldId}
          size="large"
          type="tel"
          autoComplete="tel"
          value={typed}
          onChange={setTyped}
          error={
            vm.problem === "phone"
              ? t("client.sign-in.problem.phone")
              : undefined
          }
        />
      </div>
      <Button
        size="phone-56"
        variant="primary"
        softDisabled={phone === ""}
        onClick={send}
      >
        {t("client.sign-in.send")}
      </Button>
      <p style={NOTE}>{t("client.sign-in.note")}</p>
    </PhoneShell>
  );
}
