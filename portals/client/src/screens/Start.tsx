import { t } from "@signal-story/i18n";
import {
  Button,
  PageTitle,
  PhoneField,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import type { StartFields, StartVm } from "./Start.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const INTRO: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
  color: "var(--ss-color-muted)",
};

const trimmed = (fields: StartFields): StartFields => ({
  businessName: fields.businessName.trim(),
  kind: fields.kind.trim(),
  area: fields.area.trim(),
  phone: fields.phone.trim(),
  email: fields.email.trim(),
  link: fields.link.trim(),
});

export type StartScreenProps = {
  vm: StartVm;
  /** Send my two codes was pressed with everything filled in (the link is optional). The values are trimmed. */
  onSend?: (fields: StartFields) => void;
};

/** client/Start (board "Get your free preview"): five fields and an optional link, then two codes on their way. */
export function StartScreen({ vm, onSend }: StartScreenProps) {
  // What the owner has typed. It starts from the view model and takes a new view model's fields when they change.
  const key = JSON.stringify(vm.fields);
  const [seen, setSeen] = useState(key);
  const [typed, setTyped] = useState(vm.fields);
  if (seen !== key) {
    setSeen(key);
    setTyped(vm.fields);
  }
  const set = (name: keyof StartFields) => (value: string) =>
    setTyped((now) => ({ ...now, [name]: value }));
  const clean = trimmed(typed);
  const ready =
    clean.businessName !== "" &&
    clean.kind !== "" &&
    clean.area !== "" &&
    clean.phone !== "" &&
    clean.email !== "";
  return (
    <PhoneShell
      topBar={<PhoneTopBar />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            softDisabled={!ready}
            onClick={() => {
              if (!ready) return;
              onSend?.(clean);
            }}
          >
            {t("client.start.send")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.start.title")}</PageTitle>
        <p style={INTRO}>{t("client.start.intro")}</p>
      </div>
      <PhoneField
        label={t("client.start.fields.businessName")}
        value={typed.businessName}
        onChange={set("businessName")}
        autoComplete="organization"
      />
      <PhoneField
        label={t("client.start.fields.kind")}
        value={typed.kind}
        onChange={set("kind")}
      />
      <PhoneField
        label={t("client.start.fields.area")}
        value={typed.area}
        onChange={set("area")}
      />
      <PhoneField
        label={t("client.start.fields.phone")}
        type="tel"
        autoComplete="tel"
        value={typed.phone}
        onChange={set("phone")}
        error={vm.problem?.phone ? t("client.start.problem.phone") : undefined}
      />
      <PhoneField
        label={t("client.start.fields.email")}
        type="email"
        autoComplete="email"
        value={typed.email}
        onChange={set("email")}
        error={vm.problem?.email ? t("client.start.problem.email") : undefined}
      />
      <PhoneField
        label={t("client.start.fields.link")}
        placeholder={t("client.start.linkPlaceholder")}
        type="text"
        value={typed.link}
        onChange={set("link")}
      />
    </PhoneShell>
  );
}
