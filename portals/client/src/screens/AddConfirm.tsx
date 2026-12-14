import { t } from "@signal-story/i18n";
import {
  Button,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import type { MouseEvent } from "react";
import type { AddConfirmVm } from "./AddConfirm.vm.ts";
import { FactPanel } from "./FactPanel.tsx";
import { formatRand } from "./money.ts";
import { LEDE, TITLE_BLOCK } from "./phoneText.ts";

/** Where the back arrow and "Not now" go: the list of add-ons the owner came from. */
const BACK_HREF = "/add-ons";

export type AddConfirmScreenProps = {
  vm: AddConfirmVm;
  /** Add and pay was pressed. Ignored while `vm.submitting` (a second tap never charges twice). */
  onConfirm?: () => void;
  /** The back arrow and "Not now" both call this on a click. The router navigates (and prevents the page load) here. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/**
 * client/AddConfirm: what an add-on (or the upgrade) costs today and from the next payment day, then Add and pay.
 * The upgrade confirm (gap G3) is this screen with `vm.addOn` set to "upgrade".
 */
export function AddConfirmScreen({
  vm,
  onConfirm,
  onBack,
}: AddConfirmScreenProps) {
  const today = formatRand(vm.todayCents);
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
            onClick={() => onConfirm?.()}
          >
            {t(`client.add-confirm.items.${vm.addOn}.pay`, { amount: today })}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            href={BACK_HREF}
            onClick={onBack}
          >
            {t("client.add-confirm.notNow")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">
          {t(`client.add-confirm.items.${vm.addOn}.title`)}
        </PageTitle>
        <p style={LEDE}>{t(`client.add-confirm.items.${vm.addOn}.lede`)}</p>
      </div>
      <FactPanel
        rows={[
          {
            id: "today",
            label: t("client.add-confirm.facts.today", {
              range: vm.rangeLabel,
            }),
            value: today,
            strong: true,
          },
          {
            id: "since",
            label: t("client.add-confirm.facts.since", { date: vm.fromLabel }),
            value: t("client.add-confirm.moreMonth", {
              amount: formatRand(vm.extraMonthlyCents),
            }),
          },
          {
            id: "newMonthly",
            label: t("client.add-confirm.facts.newMonthly"),
            value: formatRand(vm.newMonthlyCents),
          },
          {
            id: "method",
            label: t("client.add-confirm.facts.method"),
            value: t("client.add-confirm.cardEnding", {
              last4: vm.method.last4,
            }),
          },
        ]}
      />
    </PhoneShell>
  );
}
