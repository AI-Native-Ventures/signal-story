import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  RadioMark,
  StickyFooter,
  TickList,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useState } from "react";
import type { PlanChoice, PlanId, PlansVm } from "./Plans.vm.ts";

// A plan card: the mark, the name and the price on one line, then what is in it. The sizes are the phone type roles; the
// price is the stat-small size on the title-medium line, as the board draws it.
const CARD_HEAD: CSSProperties = {
  display: "flex",
  gap: 12,
  alignItems: "flex-start",
};
const MARK: CSSProperties = {
  flex: "none",
  marginTop: 2,
  display: "flex",
};
const CARD_TITLE: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-phone-strong-size)",
  lineHeight: "var(--ss-type-phone-strong-line-height)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const PRICE_BLOCK: CSSProperties = { flex: "none", textAlign: "right" };
const PRICE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-stat-sm-size)",
  lineHeight: "var(--ss-type-title-md-line-height)",
  fontWeight: "var(--ss-type-stat-sm-weight)",
};
const PER_MONTH: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-lh-size)",
  lineHeight: "var(--ss-type-admin-caption-lh-line-height)",
  color: "var(--ss-color-muted)",
};
// The board's 14 over 21 line has no type token for the 21, so it is built from two spacing tokens: 20 and the 1 hairline.
const FINE_PRINT: CSSProperties = {
  margin: 0,
  marginTop: 6,
  textAlign: "center",
  fontSize: "var(--ss-type-phone-meta-size)",
  lineHeight: "calc(var(--ss-space-20) + var(--ss-border-width-hairline))",
  color: "var(--ss-color-muted)",
};

const FEATURES: Record<PlanId, readonly string[]> = {
  plan1: ["site", "posts", "changes"],
  plan2: ["base", "daily", "brand"],
};

export type PlansScreenProps = {
  vm: PlansVm;
  /** Continue, with the plan and the posting extra as they are on screen. Not called while it is busy or no plan is picked. */
  onContinue?: (choice: PlanChoice) => void;
  /** The back arrow. The router calls `preventDefault()` for a plain left click; without it the arrow is a plain link. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** One plan's words, from the screen's strings. Written out per plan so every key is a literal the scan can read. */
function planTitle(id: PlanId): string {
  return id === "plan1"
    ? t("client.plans.plan1.title")
    : t("client.plans.plan2.title");
}
function planFeature(id: PlanId, feature: string, basePrice: string): string {
  return t(`client.plans.${id}.features.${feature}`, { price: basePrice });
}

/** client/Plans: pick a plan, and say whether we should do the posting. No setup fee, cancel any time. */
export function PlansScreen({ vm, onContinue, onBack }: PlansScreenProps) {
  // What the owner picked holds only while the view model it was made against is still the one on screen: a new `plan` or
  // `withPosting` from the host wins, so nothing stale is ever sent.
  const [pickedPlan, setPickedPlan] = useState<{
    base: PlanId;
    plan: PlanId;
  } | null>(null);
  const [pickedPosting, setPickedPosting] = useState<{
    base: boolean;
    on: boolean;
  } | null>(null);

  const offered = (id: PlanId) => vm.plans.some((option) => option.id === id);
  const wanted =
    pickedPlan !== null &&
    pickedPlan.base === vm.plan &&
    offered(pickedPlan.plan)
      ? pickedPlan.plan
      : vm.plan;
  // A plan that is not on offer is never picked, so Continue can never send one.
  const plan = offered(wanted) ? wanted : null;
  const posting =
    pickedPosting !== null && pickedPosting.base === vm.withPosting
      ? pickedPosting.on
      : vm.withPosting;
  const basePrice =
    vm.plans.find((option) => option.id === "plan1")?.price ?? "";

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
            loading={vm.continuing}
            disabled={plan === null}
            onClick={() => {
              if (plan !== null) onContinue?.({ plan, posting });
            }}
          >
            {t("client.plans.continue")}
          </Button>
          <p style={FINE_PRINT}>{t("client.plans.fine")}</p>
        </StickyFooter>
      }
    >
      <PageTitle surface="phone">{t("client.plans.title")}</PageTitle>
      {vm.plans.map((option) => (
        <ChoiceCard
          key={option.id}
          variant="compact"
          selected={plan === option.id}
          onChange={() => setPickedPlan({ base: vm.plan, plan: option.id })}
        >
          <span style={CARD_HEAD}>
            <span style={MARK}>
              <RadioMark checked={plan === option.id} />
            </span>
            <span style={CARD_TITLE}>{planTitle(option.id)}</span>
            <span style={PRICE_BLOCK}>
              <span style={PRICE}>{option.price}</span>
              <span style={PER_MONTH}>{t("client.plans.month")}</span>
            </span>
          </span>
          <TickList
            items={FEATURES[option.id].map((feature) => ({
              id: feature,
              text: planFeature(option.id, feature, basePrice),
            }))}
          />
        </ChoiceCard>
      ))}
      <ChoiceCard
        variant="addon"
        selected={posting}
        onChange={(on) => setPickedPosting({ base: vm.withPosting, on })}
      >
        <ChoiceCardText
          title={t("client.plans.posting.title")}
          detail={t("client.plans.posting.detail", { price: vm.postingPrice })}
        />
      </ChoiceCard>
    </PhoneShell>
  );
}
