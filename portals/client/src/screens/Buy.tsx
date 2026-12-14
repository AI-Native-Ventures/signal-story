import { t } from "@signal-story/i18n";
import {
  Button,
  Icon,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  TickList,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { BuyVm } from "./Buy.vm.ts";
import { FactPanel } from "./FactPanel.tsx";
import { formatRand } from "./money.ts";
import { LEDE, TITLE_BLOCK } from "./phoneText.ts";

/** Where the back arrow goes: the three choices the owner came from. */
const BACK_HREF = "/cancel";

const SECURE: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: 6,
  marginTop: 6,
  fontSize: "var(--ss-type-phone-caption-size)",
  color: "var(--ss-color-muted)",
};

export type BuyScreenProps = {
  vm: BuyVm;
  /** Pay was pressed. Ignored while `vm.submitting` (a second tap never charges twice). */
  onPay?: () => void;
  /** The back arrow calls this on a click. The router navigates (and prevents the page load) here. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/Buy: what buying the website costs, what stops and when, and what the owner gets. */
export function BuyScreen({ vm, onPay, onBack }: BuyScreenProps) {
  const price = formatRand(vm.priceCents);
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
            onClick={() => onPay?.()}
          >
            {t("client.buy.pay", { amount: price })}
          </Button>
          <div style={SECURE}>
            <Icon name="lock" size={16} />
            <span>{t("client.buy.secure")}</span>
          </div>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.buy.title")}</PageTitle>
        <p style={LEDE}>{t("client.buy.lede")}</p>
      </div>
      <FactPanel
        rows={[
          {
            id: "once",
            label: t("client.buy.facts.once"),
            value: price,
            strong: true,
          },
          {
            id: "monthly",
            label: t("client.buy.facts.monthly"),
            value: vm.monthlyStopsLabel,
          },
          {
            id: "posts",
            label: t("client.buy.facts.posts"),
            value: vm.postsStopLabel,
          },
        ]}
      />
      <TickList
        items={[
          { id: "address", text: t("client.buy.points.address") },
          { id: "cloudflare", text: t("client.buy.points.cloudflare") },
          { id: "files", text: t("client.buy.points.files") },
        ]}
      />
    </PhoneShell>
  );
}
