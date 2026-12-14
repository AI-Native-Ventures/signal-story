import { t } from "@signal-story/i18n";
import {
  Button,
  Checkbox,
  ChoiceCard,
  ChoiceCardText,
  Icon,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  TextLink,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useId, useState } from "react";
import type {
  PayChoice,
  PayForm,
  PayMethod,
  PayPicks,
  PayVm,
} from "./Pay.vm.ts";

const QUOTE_ROW: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  gap: 12,
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
};
const QUOTE_LABEL: CSSProperties = { color: "var(--ss-color-muted)" };
const QUOTE_VALUE: CSSProperties = {
  textAlign: "right",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
const QUOTE_TODAY: CSSProperties = {
  ...QUOTE_VALUE,
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const GROUP: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 10,
  // A fieldset groups the cards for assistive technology; its own border, padding and margin are taken off.
  margin: 0,
  padding: 0,
  border: 0,
  minWidth: 0,
};
const GROUP_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
const TICKS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 10,
};
const TICK_ROW: CSSProperties = {
  display: "flex",
  gap: 12,
  alignItems: "flex-start",
};
const TICK_TEXT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};
// The board draws the words of the terms link smaller than the sentence around it: 13, semibold.
const TERMS_LINK: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
const SECURE_ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "var(--ss-space-6)",
  marginTop: "var(--ss-space-6)",
  fontSize: "var(--ss-type-phone-meta-size)",
  color: "var(--ss-color-muted)",
};

export type PayScreenProps = {
  vm: PayVm;
  /** The picks changed (a way to pay, a tick). The host may refresh the checkout to match. */
  onChange?: (picks: PayPicks) => void;
  /**
   * Pay was pressed and the form is about to be posted. Called once with what is on screen, just before the POST, so the
   * host can record the owner's ticks. Not called while Pay cannot be pressed.
   */
  onPay?: (choice: PayChoice) => void;
  /** The back arrow. The router calls `preventDefault()` for a plain left click; without it the arrow is a plain link. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** The terms and privacy notice link. Same rule as `onBack`. */
  onTerms?: (event: MouseEvent<HTMLElement>) => void;
};

/**
 * Posts the hosted PayFast form: a real, hidden `<form method="POST">` with one hidden input per field, in order, added to
 * the page and submitted. The browser leaves for PayFast with a page load, as PayFast's hosted page needs; nothing is fetched.
 */
function postToPayFast(form: PayForm) {
  const el = document.createElement("form");
  el.method = "POST";
  el.action = form.action;
  el.hidden = true;
  for (const field of form.fields) {
    const input = document.createElement("input");
    input.type = "hidden";
    input.name = field.name;
    input.value = field.value;
    el.appendChild(input);
  }
  document.body.appendChild(el);
  el.submit();
  // The post has been made; a copy left in the page would be posted again by a later call.
  el.remove();
}

/** The words of a way to pay. Written out per way so every key is a literal the scan can read. */
function methodWords(method: PayMethod): { title: string; detail: string } {
  return method === "card"
    ? {
        title: t("client.pay.methods.card.title"),
        detail: t("client.pay.methods.card.detail"),
      }
    : {
        title: t("client.pay.methods.debitOrder.title"),
        detail: t("client.pay.methods.debitOrder.detail"),
      };
}

/** client/Pay: the quote, how to pay, the two ticks, then Pay with PayFast's own hosted page. */
export function PayScreen({
  vm,
  onChange,
  onPay,
  onBack,
  onTerms,
}: PayScreenProps) {
  // What the owner picked and ticked holds only while the view model it was made against is still the one on screen: a new
  // `method`, `termsAccepted` or `whatsapp` from the host wins, so nothing stale is ever paid.
  const [edit, setEdit] = useState<{ base: PayPicks; value: PayPicks } | null>(
    null,
  );
  const methodLabelId = useId();
  const termsTextId = useId();
  const whatsappTextId = useId();

  const base: PayPicks = {
    method: vm.method,
    termsAccepted: vm.termsAccepted,
    whatsapp: vm.whatsapp,
  };
  const current =
    edit !== null &&
    edit.base.method === base.method &&
    edit.base.termsAccepted === base.termsAccepted &&
    edit.base.whatsapp === base.whatsapp
      ? edit.value
      : base;
  // A way that is not on offer is never picked, so Pay can never post one.
  const picks: PayPicks = {
    ...current,
    method:
      current.method !== null && vm.methods.includes(current.method)
        ? current.method
        : null,
  };

  const update = (patch: Partial<PayPicks>) => {
    const next: PayPicks = { ...picks, ...patch };
    setEdit({ base, value: next });
    onChange?.(next);
  };

  const canPay = picks.method !== null && picks.termsAccepted && !vm.paying;
  const pay = () => {
    if (picks.method === null || !canPay) return;
    onPay?.({ ...picks, method: picks.method });
    postToPayFast(vm.form);
  };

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
            loading={vm.paying}
            disabled={picks.method === null || !picks.termsAccepted}
            onClick={pay}
          >
            {t("client.pay.pay", { amount: vm.todayAmount })}
          </Button>
          <div style={SECURE_ROW}>
            <Icon name="lock" size={16} />
            <span>{t("client.pay.secure")}</span>
          </div>
        </StickyFooter>
      }
    >
      <PageTitle surface="phone">{t("client.pay.title")}</PageTitle>
      <Panel surface="phone" gap={8}>
        <div style={QUOTE_ROW}>
          <span style={QUOTE_LABEL}>{t("client.pay.rows.plan")}</span>
          <span style={QUOTE_VALUE}>{vm.planName}</span>
        </div>
        <div style={QUOTE_ROW}>
          <span style={QUOTE_LABEL}>
            {t("client.pay.rows.today", { period: vm.todayPeriod })}
          </span>
          <span style={QUOTE_TODAY}>{vm.todayAmount}</span>
        </div>
        <div style={QUOTE_ROW}>
          <span style={QUOTE_LABEL}>
            {t("client.pay.rows.then", { day: vm.thenDay })}
          </span>
          <span style={QUOTE_VALUE}>{vm.thenAmount}</span>
        </div>
        <div style={QUOTE_ROW}>
          <span style={QUOTE_LABEL}>{t("client.pay.rows.number")}</span>
          <span style={QUOTE_VALUE}>{vm.phone}</span>
        </div>
      </Panel>
      <fieldset style={GROUP} aria-labelledby={methodLabelId}>
        <span style={GROUP_LABEL} id={methodLabelId}>
          {t("client.pay.methodLabel")}
        </span>
        {vm.methods.map((method) => {
          const words = methodWords(method);
          return (
            <ChoiceCard
              key={method}
              selected={picks.method === method}
              onChange={() => update({ method })}
            >
              <ChoiceCardText title={words.title} detail={words.detail} />
            </ChoiceCard>
          );
        })}
      </fieldset>
      <div style={TICKS}>
        <div style={TICK_ROW}>
          <Checkbox
            surface="phone"
            labelledBy={termsTextId}
            checked={picks.termsAccepted}
            onChange={(termsAccepted) => update({ termsAccepted })}
          />
          <span style={TICK_TEXT} id={termsTextId}>
            {t("client.pay.terms.before")}
            <span style={TERMS_LINK}>
              <TextLink href={vm.termsHref} inheritText onClick={onTerms}>
                {t("client.pay.terms.link")}
              </TextLink>
            </span>
            {t("client.pay.terms.after")}
          </span>
        </div>
        <div style={TICK_ROW}>
          <Checkbox
            surface="phone"
            labelledBy={whatsappTextId}
            checked={picks.whatsapp}
            onChange={(whatsapp) => update({ whatsapp })}
          />
          <span style={TICK_TEXT} id={whatsappTextId}>
            {t("client.pay.whatsapp")}
          </span>
        </div>
      </div>
    </PhoneShell>
  );
}
