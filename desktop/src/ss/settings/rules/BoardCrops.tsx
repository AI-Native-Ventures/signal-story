import { t } from "@signal-story/i18n";
import { HairlineRow, StepFlow, StepFlowItem, Switch } from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import { Quantity } from "./rulesFields.tsx";
import type { RulesSection, RulesSectionContext } from "./sections.ts";

// "When a payment fails" and "Posts we put up for clients" are Phase 4's sections (P4-T17). Until it merges, the board's
// own picture of each is drawn here from the same view model, so the page matches the board. They are inert: nothing in
// them edits, nothing marks them changed, they add nothing to a Save and the patch has no key for them. P4-T17 replaces
// `usePaymentFailsCrop` and `usePostsCrop` in sections.ts with its own hooks, one line each, and this file goes.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const nothing = () => undefined;

const STEPS = [
  ["retryDays", "retryText", "retryLabel"],
  ["callDays", "callText", "callLabel"],
  ["pauseDays", "pauseText", "pauseLabel"],
  ["downDays", "downText", "downLabel"],
] as const;

export function usePaymentFailsCrop({ vm }: RulesSectionContext): RulesSection {
  const title = t("p6.rules.sections.paymentFails");
  return {
    key: "payment_fails",
    title,
    order: 2,
    dirty: () => false,
    save: () => ({}),
    settle: nothing,
    refuse: nothing,
    undo: nothing,
    render: () => (
      <StepFlow label={title}>
        <StepFlowItem title={t("p6.rules.paymentFails.day0")}>
          {t("p6.rules.paymentFails.day0Text")}
        </StepFlowItem>
        {STEPS.map(([field, text, label], index) => (
          <StepFlowItem
            key={field}
            last={index === STEPS.length - 1}
            control={
              <Quantity
                readOnly
                value={String(vm.paymentFails[field])}
                unit={t("p6.rules.paymentFails.days")}
                label={t(`p6.rules.paymentFails.${label}`)}
                onChange={nothing}
              />
            }
          >
            {t(`p6.rules.paymentFails.${text}`)}
          </StepFlowItem>
        ))}
      </StepFlow>
    ),
  };
}

const LIST: CSSProperties = { display: "flex", flexDirection: "column" };

export function usePostsCrop({ vm }: RulesSectionContext): RulesSection {
  const ids = useId();
  return {
    key: "posts",
    title: t("p6.rules.sections.posts"),
    order: 3,
    dirty: () => false,
    save: () => ({}),
    settle: nothing,
    refuse: nothing,
    undo: nothing,
    render: () => (
      <div style={LIST}>
        <HairlineRow surface="admin">
          <span id={`${ids}-day`}>{t("p6.rules.posts.onTheDay")}</span>
          <Switch
            surface="admin"
            labelledBy={`${ids}-day`}
            checked={vm.posts.postOnTheDay}
            readOnly
            onChange={nothing}
          />
        </HairlineRow>
        <HairlineRow surface="admin">
          <span id={`${ids}-approve`}>{t("p6.rules.posts.approveFirst")}</span>
          <Switch
            surface="admin"
            labelledBy={`${ids}-approve`}
            checked={vm.posts.clientsCanApproveFirst}
            readOnly
            onChange={nothing}
          />
        </HairlineRow>
      </div>
    ),
  };
}
