import { t } from "@signal-story/i18n";
import {
  Button,
  ChoicePill,
  Notice,
  PageTitle,
  PhoneField,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import {
  type ApplyFormVm,
  HOUR_CHOICES,
  SPEAKS,
  fieldsFilled,
  pickHours,
  setText,
  toggleSpeaks,
} from "./ApplyForm.vm.ts";

// A group of pills has no library component for its label, so the label takes the field label's own type tokens (the
// 15 over 22 semibold the PhoneField label uses).
const GROUP: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const GROUP_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
  lineHeight: "var(--ss-type-admin-item-line-height)",
  color: "var(--ss-color-ink)",
};
const PILLS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};

export type ApplyFormScreenProps = {
  vm: ApplyFormVm;
  /** Called with the next view model on every typing and every pill. The screen shows only what the view model says. */
  onChange?: (next: ApplyFormVm) => void;
  /** "Next" calls this. It is never called while a field is empty or a request is on its way. */
  onNext?: () => void;
  /** The back arrow calls this on a click, as in the other entry screens. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** entrepreneur/ApplyForm: About you. Name, WhatsApp number, where you live, what you speak, the hours a week. */
export function ApplyFormScreen({
  vm,
  onChange,
  onNext,
  onBack,
}: ApplyFormScreenProps) {
  return (
    <PhoneShell
      topBar={<PhoneTopBar backHref={vm.backHref} onBack={onBack} />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            disabled={!fieldsFilled(vm)}
            loading={vm.sending}
            onClick={() => onNext?.()}
          >
            {t("entrepreneur.apply-form.next")}
          </Button>
        </StickyFooter>
      }
    >
      <PageTitle surface="phone">
        {t("entrepreneur.apply-form.title")}
      </PageTitle>
      {vm.problem === null ? null : (
        <Notice surface="phone" tone="danger">
          {t(`entrepreneur.apply-form.problem.${vm.problem}`)}
        </Notice>
      )}
      <PhoneField
        label={t("entrepreneur.apply-form.name")}
        value={vm.name}
        disabled={vm.sending}
        autoComplete="name"
        onChange={(value) => onChange?.(setText(vm, "name", value))}
      />
      <PhoneField
        label={t("entrepreneur.apply-form.cell")}
        type="tel"
        value={vm.cell}
        disabled={vm.sending}
        autoComplete="tel"
        onChange={(value) => onChange?.(setText(vm, "cell", value))}
      />
      <PhoneField
        label={t("entrepreneur.apply-form.area")}
        value={vm.area}
        disabled={vm.sending}
        onChange={(value) => onChange?.(setText(vm, "area", value))}
      />
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset draws a border, padding and a legend the board does not */}
      <div role="group" aria-labelledby="apply-form-speaks" style={GROUP}>
        <span id="apply-form-speaks" style={GROUP_LABEL}>
          {t("entrepreneur.apply-form.speaks")}
        </span>
        <div style={PILLS}>
          {SPEAKS.map((code) => (
            <ChoicePill
              key={code}
              surface="phone"
              disabled={vm.sending}
              selected={vm.speaks.includes(code)}
              onChange={() => onChange?.(toggleSpeaks(vm, code))}
            >
              {t(`entrepreneur.apply-form.language.${code}`)}
            </ChoicePill>
          ))}
        </div>
      </div>
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset draws a border, padding and a legend the board does not */}
      <div role="group" aria-labelledby="apply-form-hours" style={GROUP}>
        <span id="apply-form-hours" style={GROUP_LABEL}>
          {t("entrepreneur.apply-form.hours")}
        </span>
        <div style={PILLS}>
          {HOUR_CHOICES.map((choice) => (
            <ChoicePill
              key={choice}
              surface="phone"
              disabled={vm.sending}
              selected={vm.hours === choice}
              onChange={() => onChange?.(pickHours(vm, choice))}
            >
              {t(`entrepreneur.apply-form.hour.${choice}`)}
            </ChoicePill>
          ))}
        </div>
      </div>
    </PhoneShell>
  );
}
