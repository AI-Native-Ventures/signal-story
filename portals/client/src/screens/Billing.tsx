import { t } from "@signal-story/i18n";
import {
  Button,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  navigateClick,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { BillingVm } from "./Billing.vm.ts";
import { FactPanel } from "./FactPanel.tsx";
import { PlanTabBar, type PlanTab } from "./PlanTabBar.tsx";
import { formatRand } from "./money.ts";
import { CAPTION, ROW_TITLE } from "./phoneText.ts";

/** The pages a link on this screen goes to. The router passes its own navigation in `onNavigate`; without it they are plain links. */
export type BillingTarget = "add-ons" | "payments" | "account" | "cancel";

const HREFS: Record<BillingTarget, string> = {
  "add-ons": "/add-ons",
  payments: "/payments",
  account: "/account",
  cancel: "/cancel",
};

const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: 12,
  padding: "12px 0",
  borderBottom: "var(--ss-border-hairline)",
};
const TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};

export type BillingScreenProps = {
  vm: BillingVm;
  /** A plain click on a link that goes to another page (See, See all, Open, Cancel my plan). Call `preventDefault()` to navigate in the app. */
  onNavigate?: (target: BillingTarget, event: MouseEvent<HTMLElement>) => void;
  /** A tab of the bar. */
  onTab?: (tab: PlanTab, event: MouseEvent<HTMLElement>) => void;
  /** Upgrade was pressed. Only drawn when the view model has an upgrade offer. */
  onUpgrade?: () => void;
  /** Change (the card) was pressed. */
  onChangeCard?: () => void;
};

/** client/Billing: the plan, what it costs, the next payment and the card, then the ways to change any of it. */
export function BillingScreen({
  vm,
  onNavigate,
  onTab,
  onUpgrade,
  onChangeCard,
}: BillingScreenProps) {
  const go = (target: BillingTarget) => navigateClick(target, onNavigate);
  const invoice = vm.lastInvoice;
  const invoiceLine = (() => {
    if (invoice === undefined) return t("client.billing.invoices.none");
    const amounts = {
      date: invoice.dateLabel,
      amount: formatRand(invoice.amountCents),
    };
    return invoice.paid
      ? t("client.billing.invoices.paid", amounts)
      : t("client.billing.invoices.notPaid", amounts);
  })();
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.businessName} />}
      tabBar={<PlanTabBar active="plan" onNavigate={onTab} />}
    >
      <PageTitle surface="phone">{t("client.billing.title")}</PageTitle>
      <FactPanel
        rows={[
          {
            id: "plan",
            label: t("client.billing.facts.plan"),
            value: vm.planName,
          },
          {
            id: "pay",
            label: t("client.billing.facts.pay"),
            value: t("client.billing.perMonth", {
              amount: formatRand(vm.monthlyCents),
            }),
            strong: true,
          },
          {
            id: "next",
            label: t("client.billing.facts.next"),
            value: vm.nextPaymentLabel,
          },
          {
            id: "method",
            label: t("client.billing.facts.method"),
            value: t("client.billing.cardEnding", { last4: vm.card.last4 }),
          },
        ]}
      />
      <div style={LIST}>
        <div style={ROW}>
          <span style={TEXT}>
            <span style={ROW_TITLE}>{t("client.billing.addMore.title")}</span>
            <span style={CAPTION}>{t("client.billing.addMore.caption")}</span>
          </span>
          <Button
            size="phone-44"
            variant="secondary"
            href={HREFS["add-ons"]}
            onClick={go("add-ons")}
          >
            {t("client.billing.addMore.action")}
          </Button>
        </div>
        {vm.upgradeMonthlyCents === undefined ? null : (
          <div style={ROW}>
            <span style={TEXT}>
              <span style={ROW_TITLE}>{t("client.billing.upgrade.title")}</span>
              <span style={CAPTION}>
                {t("client.billing.upgrade.caption", {
                  amount: formatRand(vm.upgradeMonthlyCents),
                })}
              </span>
            </span>
            <Button
              size="phone-44"
              variant="secondary"
              onClick={() => onUpgrade?.()}
            >
              {t("client.billing.upgrade.action")}
            </Button>
          </div>
        )}
        <div style={ROW}>
          <span style={TEXT}>
            <span style={ROW_TITLE}>{t("client.billing.invoices.title")}</span>
            <span style={CAPTION}>{invoiceLine}</span>
          </span>
          <Button
            size="phone-44"
            variant="secondary"
            href={HREFS.payments}
            onClick={go("payments")}
          >
            {t("client.billing.invoices.action")}
          </Button>
        </div>
        <div style={ROW}>
          <span style={TEXT}>
            <span style={ROW_TITLE}>{t("client.billing.card.title")}</span>
            <span style={CAPTION}>{t("client.billing.card.caption")}</span>
          </span>
          <Button
            size="phone-44"
            variant="secondary"
            onClick={() => onChangeCard?.()}
          >
            {t("client.billing.card.action")}
          </Button>
        </div>
        <div style={ROW}>
          <span style={TEXT}>
            <span style={ROW_TITLE}>{t("client.billing.account.title")}</span>
            <span style={CAPTION}>{t("client.billing.account.caption")}</span>
          </span>
          <Button
            size="phone-44"
            variant="secondary"
            href={HREFS.account}
            onClick={go("account")}
          >
            {t("client.billing.account.action")}
          </Button>
        </div>
      </div>
      <Button
        size="phone-text"
        variant="ghost"
        href={HREFS.cancel}
        onClick={go("cancel")}
      >
        {t("client.billing.cancel")}
      </Button>
    </PhoneShell>
  );
}
