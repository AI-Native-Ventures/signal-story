import { t } from "@signal-story/i18n";
import { HairlineRow, StepFlow, StepFlowItem, Switch } from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import type {
  PaymentFailsValues,
  PostsValues,
} from "./RulesTimersScreen.vm.ts";
import { Quantity, countError, hasErrors } from "./rulesFields.tsx";
import type { RulesSection, RulesSectionContext } from "./sections.ts";
import { saveDraft, useSectionDraft } from "./useSectionDraft.ts";

// "When a payment fails" and "Posts we put up for clients" are Phase 4's sections (P4-T17). Until it merges, the board's
// own picture of each is drawn here from the same view model, so the page matches the board. P4-T17 replaces
// `usePaymentFailsCrop` and `usePostsCrop` in sections.ts with its own hooks, one line each, and this file goes.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

type PayDraft = { [K in keyof PaymentFailsValues]: string };

const toPayDraft = (v: PaymentFailsValues): PayDraft => ({
  retryDays: String(v.retryDays),
  callDays: String(v.callDays),
  pauseDays: String(v.pauseDays),
  downDays: String(v.downDays),
});

const STEPS = [
  ["retryDays", "retryText", "retryLabel"],
  ["callDays", "callText", "callLabel"],
  ["pauseDays", "pauseText", "pauseLabel"],
  ["downDays", "downText", "downLabel"],
] as const;

export function usePaymentFailsCrop({
  vm,
  onSave,
}: RulesSectionContext): RulesSection {
  const d = useSectionDraft(toPayDraft(vm.paymentFails));
  const { draft } = d;
  const errors = {
    retryDays: countError(draft.retryDays, 1, 999),
    callDays: countError(draft.callDays, 1, 999),
    pauseDays: countError(draft.pauseDays, 1, 999),
    downDays: countError(draft.downDays, 1, 999),
  };
  const title = t("p6.rules.sections.paymentFails");
  return {
    key: "payment_fails",
    title,
    order: 2,
    dirty: () => d.dirty,
    undo: d.undo,
    save: () => {
      const sent = draft;
      const changes: Partial<PaymentFailsValues> = {};
      for (const [key] of STEPS) {
        if (draft[key] !== d.base[key])
          changes[key] = Number(draft[key].trim());
      }
      return saveDraft({
        invalid: hasErrors(errors),
        send: () =>
          Object.keys(changes).length > 0
            ? onSave?.({ paymentFails: changes })
            : undefined,
        done: () => d.saved(sent),
        refused: d.refused,
      });
    },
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
                value={draft[field]}
                unit={t("p6.rules.paymentFails.days")}
                label={t(`p6.rules.paymentFails.${label}`)}
                error={errors[field] ?? d.server[field]}
                onChange={(value) =>
                  d.edit((x) => ({ ...x, [field]: value }), [field])
                }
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

export function usePostsCrop({
  vm,
  onSave,
}: RulesSectionContext): RulesSection {
  const ids = useId();
  const d = useSectionDraft(vm.posts);
  const { draft } = d;
  return {
    key: "posts",
    title: t("p6.rules.sections.posts"),
    order: 3,
    dirty: () => d.dirty,
    undo: d.undo,
    save: () => {
      const sent = draft;
      const changes: Partial<PostsValues> = {};
      if (draft.postOnTheDay !== d.base.postOnTheDay)
        changes.postOnTheDay = draft.postOnTheDay;
      if (draft.clientsCanApproveFirst !== d.base.clientsCanApproveFirst)
        changes.clientsCanApproveFirst = draft.clientsCanApproveFirst;
      return saveDraft({
        invalid: false,
        send: () =>
          Object.keys(changes).length > 0
            ? onSave?.({ posts: changes })
            : undefined,
        done: () => d.saved(sent),
        refused: d.refused,
      });
    },
    render: () => (
      <div style={LIST}>
        <HairlineRow surface="admin">
          <span id={`${ids}-day`}>{t("p6.rules.posts.onTheDay")}</span>
          <Switch
            surface="admin"
            labelledBy={`${ids}-day`}
            checked={draft.postOnTheDay}
            onChange={(checked) =>
              d.edit((x) => ({ ...x, postOnTheDay: checked }))
            }
          />
        </HairlineRow>
        <HairlineRow surface="admin">
          <span id={`${ids}-approve`}>{t("p6.rules.posts.approveFirst")}</span>
          <Switch
            surface="admin"
            labelledBy={`${ids}-approve`}
            checked={draft.clientsCanApproveFirst}
            onChange={(checked) =>
              d.edit((x) => ({ ...x, clientsCanApproveFirst: checked }))
            }
          />
        </HairlineRow>
      </div>
    ),
  };
}
