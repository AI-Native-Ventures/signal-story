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
import type { CSSProperties, MouseEvent } from "react";
import { FactPanel } from "./FactPanel.tsx";
import type { FixPayMethod, FixPayVm } from "./FixPay.vm.ts";
import { formatRand } from "./money.ts";
import { useChoice } from "./phoneState.ts";
import { CAPTION, LABEL, PARAGRAPH } from "./phoneText.ts";

/** Where the back arrow goes (the home screen that sent the owner here) and where "Talk to us" goes (the call-back request). */
const BACK_HREF = "/home";
const TALK_HREF = "/call-back";

const CHOICES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 10,
  border: 0,
  margin: 0,
  padding: 0,
  minWidth: 0,
};
const LEGEND: CSSProperties = { ...LABEL, padding: 0, marginBottom: 10 };
const DECLINED: CSSProperties = {
  ...CAPTION,
  margin: 0,
  color: "var(--ss-color-danger)",
};

export type FixPayScreenProps = {
  vm: FixPayVm;
  /** The owner picked a way to pay. */
  onChooseMethod?: (method: FixPayMethod) => void;
  /**
   * The main button was pressed, with the way picked. For card again and a new card this pays; for a debit order it only
   * asks a person to set it up (ruling R9). Ignored while `vm.submitting`.
   */
  onPay?: (method: FixPayMethod) => void;
  /** The back arrow calls this on a click. The router navigates (and prevents the page load) here. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** "I need more time. Talk to us" calls this on a click. */
  onTalk?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/FixPay: what is owed, how to pay it, and what happens if it stays unpaid. */
export function FixPayScreen({
  vm,
  onChooseMethod,
  onPay,
  onBack,
  onTalk,
}: FixPayScreenProps) {
  const [method, choose] = useChoice<FixPayMethod>(vm.method);
  const amount = formatRand(vm.amountCents);
  const pick = (next: FixPayMethod) => {
    choose(next);
    onChooseMethod?.(next);
  };
  const payLabel =
    method === "debit_order"
      ? t("client.fix-pay.askDebit")
      : t("client.fix-pay.pay", { amount });
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={BACK_HREF}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            loading={vm.submitting === true}
            onClick={() => onPay?.(method)}
          >
            {payLabel}
          </Button>
          {vm.declined ? (
            <p role="alert" style={DECLINED}>
              {t("client.fix-pay.declined")}
            </p>
          ) : null}
          <Button
            size="phone-text"
            variant="ghost"
            href={TALK_HREF}
            onClick={onTalk}
          >
            {t("client.fix-pay.talk")}
          </Button>
        </StickyFooter>
      }
    >
      <PageTitle surface="phone">{t("client.fix-pay.title")}</PageTitle>
      <FactPanel
        rows={[
          {
            id: "plan",
            label: t("client.fix-pay.facts.plan"),
            value: vm.planName,
          },
          {
            id: "due",
            label: t("client.fix-pay.facts.due"),
            value: amount,
            strong: true,
          },
          {
            id: "wasDue",
            label: t("client.fix-pay.facts.wasDue"),
            value: vm.wasDueLabel,
          },
        ]}
      />
      <fieldset style={CHOICES}>
        <legend style={LEGEND}>{t("client.fix-pay.howLabel")}</legend>
        <ChoiceCard
          selected={method === "card_again"}
          onChange={() => pick("card_again")}
        >
          <ChoiceCardText
            title={t("client.fix-pay.methods.cardAgain.title")}
            detail={t("client.fix-pay.methods.cardAgain.detail", {
              last4: vm.card.last4,
            })}
          />
        </ChoiceCard>
        <ChoiceCard
          selected={method === "new_card"}
          onChange={() => pick("new_card")}
        >
          <ChoiceCardText title={t("client.fix-pay.methods.newCard.title")} />
        </ChoiceCard>
        <ChoiceCard
          selected={method === "debit_order"}
          onChange={() => pick("debit_order")}
        >
          <ChoiceCardText
            title={t("client.fix-pay.methods.debitOrder.title")}
            detail={t("client.fix-pay.methods.debitOrder.detail")}
          />
        </ChoiceCard>
      </fieldset>
      <Panel surface="phone">
        <p style={PARAGRAPH}>
          {t("client.fix-pay.warning", {
            pauseDay: vm.pauseDay,
            takedownDay: vm.takedownDay,
          })}
        </p>
      </Panel>
    </PhoneShell>
  );
}
