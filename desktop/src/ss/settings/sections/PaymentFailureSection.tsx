import { t } from "@signal-story/i18n";
import { StepFlow, StepFlowItem } from "@signal-story/ui";
import type { SettingWrite } from "../../screens/SettingsAddons.vm.ts";
import { Quantity, countError, hasErrors } from "../rules/rulesFields.tsx";
import type {
  PaymentFailsPatch,
  PaymentFailsValues,
  RulesPatch,
  RulesTimersVm,
} from "../rules/RulesTimersScreen.vm.ts";
import type { RulesSection } from "../rules/sections.ts";
import { SectionInvalid, useSectionDraft } from "../rules/useSectionDraft.ts";

// "When a payment fails" (admin/SettingsRules): what happens on which day after a payment fails. Settings billing.retry_days
// (a list), billing.call_day, billing.pause_day and billing.takedown_day. The last three must come one after the other. The
// Rules frame mounts it with one line in settings/rules/sections.ts.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

/** The setting each field is written to. */
export const PAYMENT_FAILURE_KEYS = {
  retryDays: "billing.retry_days",
  callDays: "billing.call_day",
  pauseDays: "billing.pause_day",
  downDays: "billing.takedown_day",
} as const;

type Draft = {
  retryDays: string;
  callDays: string;
  pauseDays: string;
  downDays: string;
};

const MAX_DAY = 365;

const toDraft = (v: PaymentFailsValues): Draft => ({
  retryDays: Array.isArray(v.retryDays)
    ? v.retryDays.join(", ")
    : String(v.retryDays),
  callDays: String(v.callDays),
  pauseDays: String(v.pauseDays),
  downDays: String(v.downDays),
});

/** "1, 3, 7" as [1, 3, 7], or undefined when it is not a list of whole days, each later than the one before. */
export function parseRetryDays(text: string): number[] | undefined {
  const parts = text.split(",").map((p) => p.trim());
  if (parts.length === 0 || parts.some((p) => !/^\d{1,3}$/.test(p)))
    return undefined;
  const days = parts.map(Number);
  if (days.some((d) => d < 1 || d > MAX_DAY)) return undefined;
  for (let i = 1; i < days.length; i += 1) {
    if ((days[i] ?? 0) <= (days[i - 1] ?? 0)) return undefined;
  }
  return days;
}

function retryError(text: string): string | undefined {
  if (parseRetryDays(text)) return undefined;
  const parts = text.split(",").map((p) => p.trim());
  const numeric = parts.every((p) => /^\d{1,3}$/.test(p));
  const inRange =
    numeric && parts.every((p) => Number(p) >= 1 && Number(p) <= MAX_DAY);
  return numeric && inRange
    ? t("p4.settings.paymentFails.errors.order")
    : t("p4.settings.paymentFails.errors.list", { max: MAX_DAY });
}

type Errors = Record<keyof Draft, string | undefined>;

function errorsOf(draft: Draft): Errors {
  const errors: Errors = {
    retryDays: retryError(draft.retryDays),
    callDays: countError(draft.callDays, 1, MAX_DAY),
    pauseDays: countError(draft.pauseDays, 1, MAX_DAY),
    downDays: countError(draft.downDays, 1, MAX_DAY),
  };
  // Call, then pause, then take down: each must come after the one before it.
  const call = Number(draft.callDays.trim());
  const pause = Number(draft.pauseDays.trim());
  const down = Number(draft.downDays.trim());
  const after = t("p4.settings.paymentFails.errors.after");
  if (!errors.callDays && !errors.pauseDays && pause <= call)
    errors.pauseDays = after;
  if (!errors.pauseDays && !errors.downDays && down <= pause)
    errors.downDays = after;
  return errors;
}

const STEPS = [
  ["retryDays", "retryText", "retryLabel"],
  ["callDays", "callText", "callLabel"],
  ["pauseDays", "pauseText", "pauseLabel"],
  ["downDays", "downText", "downLabel"],
] as const;

/** A patch as the settings to write, one per changed key. */
export function paymentFailureWrites(
  patch: PaymentFailsPatch | undefined,
): SettingWrite[] {
  const writes: SettingWrite[] = [];
  for (const field of Object.keys(
    PAYMENT_FAILURE_KEYS,
  ) as (keyof PaymentFailsPatch)[]) {
    const value = patch?.[field];
    if (value !== undefined)
      writes.push({ key: PAYMENT_FAILURE_KEYS[field], value });
  }
  return writes;
}

export function usePaymentFailureSection({
  vm,
}: {
  vm: RulesTimersVm;
}): RulesSection {
  const d = useSectionDraft(toDraft(vm.paymentFails));
  const { draft } = d;
  const errors = errorsOf(draft);
  const title = t("p6.rules.sections.paymentFails");

  const patch = (): PaymentFailsPatch => {
    const out: PaymentFailsPatch = {};
    const days = parseRetryDays(draft.retryDays);
    if (
      days &&
      JSON.stringify(days) !== JSON.stringify(parseRetryDays(d.base.retryDays))
    )
      out.retryDays = days;
    for (const field of ["callDays", "pauseDays", "downDays"] as const) {
      if (draft[field] !== d.base[field])
        out[field] = Number(draft[field].trim());
    }
    return out;
  };

  return {
    key: "payment_fails",
    title,
    order: 2,
    dirty: () => d.dirty,
    undo: d.undo,
    save: (): RulesPatch => {
      if (hasErrors(errors)) throw new SectionInvalid();
      const changes = patch();
      return Object.keys(changes).length > 0 ? { paymentFails: changes } : {};
    },
    settle: () => d.saved(draft),
    refuse: d.refused,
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
                // A list ("1, 3, 7") needs more room than one number.
                width={draft[field].length > 4 ? 120 : 64}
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
