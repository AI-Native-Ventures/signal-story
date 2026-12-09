import { t } from "@signal-story/i18n";
import {
  Button,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  TickList,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { TermsVm } from "./Terms.vm.ts";

// Text has no library component yet, so it takes the type tokens: the board's 15 over 22 paragraph is the phone
// body-sm role (the only token with those numbers).
const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 6,
};
const INTRO: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};
const LEGAL: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-ink)",
};

export type TermsScreenProps = {
  vm: TermsVm;
  /**
   * The back arrow and "Back to payment" both call this on a click. The router passes its own navigation here and
   * prevents the page load; without it they are plain links to `vm.backHref`.
   */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/Terms (board F5): the terms in nine plain lines, the lawyer's text under them, a way back to payment. */
export function TermsScreen({ vm, onBack }: TermsScreenProps) {
  const prices = {
    price: vm.monthlyPrice,
    day: vm.payDay,
    buyOutPrice: vm.buyOutPrice,
  };
  const lines = [
    "price",
    "messages",
    "firstPayment",
    "live",
    "cancel",
    "buyOut",
    "address",
    "posts",
    "details",
  ].map((id) => ({ id, text: t(`client.terms.points.${id}`, prices) }));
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
            href={vm.backHref}
            onClick={onBack}
          >
            {t("client.terms.back")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.terms.title")}</PageTitle>
        <p style={INTRO}>{t("client.terms.intro")}</p>
      </div>
      <TickList items={lines} />
      <Panel surface="phone">
        <p style={LEGAL}>{vm.legalText}</p>
      </Panel>
    </PhoneShell>
  );
}
