import { t } from "@signal-story/i18n";
import {
  Button,
  LogoPreview,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  Swatch,
  SwatchRow,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { BrandVm } from "./Brand.vm.ts";
import { IconLabel } from "./IconLabel.tsx";
import { PlanTabBar, type PlanTab } from "./PlanTabBar.tsx";
import { formatRand } from "./money.ts";
import { CARD_TITLE, LABEL, PARAGRAPH } from "./phoneText.ts";

/** Where the back arrow goes (the home screen) and where "See the R1,500 plan" goes (the logo ideas). */
const BACK_HREF = "/home";
const PLANS_HREF = "/brand/pick";

/** The board lets the half-width button wrap its label onto two lines. */
const WRAP: CSSProperties = { whiteSpace: "normal" };
const ACTIONS: CSSProperties = { display: "flex", gap: 10 };
const HALF: CSSProperties = { flex: 1, minWidth: 0 };
const COLOURS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
const UPSELL: CSSProperties = {
  borderRadius: "var(--ss-radius-16)",
  background: "var(--ss-color-accent-tint)",
  border: "var(--ss-border-attention-tint)",
  padding: 16,
  display: "flex",
  flexDirection: "column",
  gap: 10,
};
const UPSELL_TEXT: CSSProperties = { ...PARAGRAPH };

export type BrandScreenProps = {
  vm: BrandVm;
  /** Save my logo was pressed. */
  onSave?: () => void;
  /** Send to WhatsApp was pressed. */
  onSend?: () => void;
  /** "See the R1,500 plan" calls this on a click. The router navigates (and prevents the page load) here. */
  onSeePlan?: (event: MouseEvent<HTMLElement>) => void;
  /** The back arrow calls this on a click. The router navigates (and prevents the page load) here. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** A tab of the bar. */
  onTab?: (tab: PlanTab, event: MouseEvent<HTMLElement>) => void;
};

/** client/Brand: the owner's logo and colours, with a way to keep them and, on a smaller plan, a rebrand offer. */
export function BrandScreen({
  vm,
  onSave,
  onSend,
  onSeePlan,
  onBack,
  onTab,
}: BrandScreenProps) {
  const plan =
    vm.upgradeMonthlyCents === undefined
      ? null
      : formatRand(vm.upgradeMonthlyCents);
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={BACK_HREF}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      tabBar={<PlanTabBar active="home" onNavigate={onTab} />}
    >
      <PageTitle surface="phone">{t("client.brand.title")}</PageTitle>
      <LogoPreview
        name={vm.logo.name}
        tagline={vm.logo.tagline}
        background={vm.logo.background}
        color={vm.logo.color}
      />
      <div style={ACTIONS}>
        <div style={HALF}>
          <Button
            size="phone-44"
            variant="secondary"
            fullWidth
            onClick={() => onSave?.()}
          >
            <IconLabel icon="download" size={18} gap={6}>
              {t("client.brand.save")}
            </IconLabel>
          </Button>
        </div>
        <div style={HALF}>
          <Button
            size="phone-44"
            variant="secondary"
            fullWidth
            onClick={() => onSend?.()}
          >
            <span style={WRAP}>{t("client.brand.send")}</span>
          </Button>
        </div>
      </div>
      <div style={COLOURS}>
        <span style={LABEL}>{t("client.brand.colours")}</span>
        <SwatchRow label={t("client.brand.colours")}>
          {vm.colours.map((colour) => (
            <Swatch key={colour.name} name={colour.name} color={colour.color} />
          ))}
        </SwatchRow>
      </div>
      {plan === null ? null : (
        <div style={UPSELL}>
          <span style={CARD_TITLE}>{t("client.brand.upsell.title")}</span>
          <span style={UPSELL_TEXT}>
            {t("client.brand.upsell.text", { plan })}
          </span>
          <Button
            size="phone-56"
            variant="primary"
            href={PLANS_HREF}
            onClick={onSeePlan}
          >
            {t("client.brand.upsell.action", { plan })}
          </Button>
        </div>
      )}
    </PhoneShell>
  );
}
