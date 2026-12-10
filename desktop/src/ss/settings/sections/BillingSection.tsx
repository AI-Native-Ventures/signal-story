import { t } from "@signal-story/i18n";
import { NumberField, SettingRow, Switch, WithUnit } from "@signal-story/ui";
import { useId } from "react";
import type { SettingWrite } from "../../screens/SettingsAddons.vm.ts";
import { countError } from "../rules/rulesFields.tsx";
import { SectionInvalid, useSectionDraft } from "../rules/useSectionDraft.ts";
import type { SettingsSection } from "./SettingsSection.ts";

// "Billing" (admin/SettingsPay, Commission and billing): the day everyone pays, whether a first payment covers only the days
// left, and the day entrepreneurs are paid. The frame of that page (P5-T20) mounts it with one line in its sections.ts and
// draws the card and its title; this takes the same section shape as the Rules sections.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type BillingValues = {
  /** billing.cycle_day: the day of the month everyone pays (1 to 28). A cycle runs from the day after to this day. */
  cycleDay: number;
  /** The first payment covers only the days left to the cycle day. */
  firstPaymentPartMonth: boolean;
  /** payouts.day: the day entrepreneurs are paid, 1 to 28, or 0 for the last day of the month. */
  entrepreneurPayDay: number;
};

export type BillingPatch = {
  billing?: Partial<BillingValues>;
};

export type BillingSectionContext = { vm: { billing: BillingValues } };

/** The setting each field is written to. `billing.first_payment_part_month` is not registered by the server yet (see the P4-T17 report). */
export const BILLING_KEYS = {
  cycleDay: "billing.cycle_day",
  firstPaymentPartMonth: "billing.first_payment_part_month",
  entrepreneurPayDay: "payouts.day",
} as const;

const LAST = 0;
const MAX_CYCLE_DAY = 28;

/** A patch as the settings to write, one per changed key. */
export function billingWrites(
  patch: Partial<BillingValues> | undefined,
): SettingWrite[] {
  const writes: SettingWrite[] = [];
  for (const field of Object.keys(BILLING_KEYS) as (keyof BillingValues)[]) {
    const value = patch?.[field];
    if (value !== undefined) writes.push({ key: BILLING_KEYS[field], value });
  }
  return writes;
}

type Draft = {
  cycleDay: string;
  firstPaymentPartMonth: boolean;
  /** "Last", or a day as typed. */
  payDay: string;
};

const toDraft = (b: BillingValues): Draft => ({
  cycleDay: String(b.cycleDay),
  firstPaymentPartMonth: b.firstPaymentPartMonth,
  payDay:
    b.entrepreneurPayDay === LAST
      ? t("p4.billing.last")
      : String(b.entrepreneurPayDay),
});

/** "Last" (any case) is 0; otherwise a whole day from 1 to 28. */
export function parsePayDay(text: string): number | undefined {
  const value = text.trim();
  if (value.toLowerCase() === t("p4.billing.last").toLowerCase()) return LAST;
  if (!/^\d{1,2}$/.test(value)) return undefined;
  const n = Number(value);
  return n >= 1 && n <= MAX_CYCLE_DAY ? n : undefined;
}

/** 26 as "26th", 22 as "22nd", 11 as "11th". The English words of the board's note. */
function ordinal(n: number): string {
  const lastTwo = n % 100;
  const suffix =
    lastTwo >= 11 && lastTwo <= 13
      ? "th"
      : (({ 1: "st", 2: "nd", 3: "rd" } as Record<number, string>)[n % 10] ??
        "th");
  return `${n}${suffix}`;
}

export function useBillingSection({
  vm,
}: BillingSectionContext): SettingsSection<BillingPatch> {
  const ids = useId();
  const d = useSectionDraft(toDraft(vm.billing));
  const { draft } = d;
  const errors = {
    cycleDay: countError(draft.cycleDay, 1, MAX_CYCLE_DAY),
    payDay:
      parsePayDay(draft.payDay) === undefined
        ? t("p4.billing.errors.payDay", { max: MAX_CYCLE_DAY })
        : undefined,
  };
  const cycle = errors.cycleDay
    ? vm.billing.cycleDay
    : Number(draft.cycleDay.trim());

  return {
    key: "billing",
    title: t("p4.billing.title"),
    // The third card of Commission and billing, after the commission and the person for support.
    order: 3,
    dirty: () => d.dirty,
    undo: d.undo,
    save: (): BillingPatch => {
      if (errors.cycleDay || errors.payDay) throw new SectionInvalid();
      const changes: Partial<BillingValues> = {};
      if (draft.cycleDay !== d.base.cycleDay)
        changes.cycleDay = Number(draft.cycleDay.trim());
      if (draft.firstPaymentPartMonth !== d.base.firstPaymentPartMonth)
        changes.firstPaymentPartMonth = draft.firstPaymentPartMonth;
      const pay = parsePayDay(draft.payDay);
      if (pay !== undefined && pay !== parsePayDay(d.base.payDay))
        changes.entrepreneurPayDay = pay;
      return Object.keys(changes).length > 0 ? { billing: changes } : {};
    },
    settle: () => d.saved(draft),
    refuse: d.refused,
    render: () => (
      <div style={{ display: "flex", flexDirection: "column" }}>
        <SettingRow
          label={t("p4.billing.payOn")}
          note={t("p4.billing.cycleNote", {
            from: ordinal(cycle + 1),
            to: ordinal(cycle),
          })}
        >
          <WithUnit unit={t("p4.billing.ofTheMonth")}>
            <NumberField
              ariaLabel={t("p4.billing.cycleDayLabel")}
              value={draft.cycleDay}
              error={errors.cycleDay ?? d.server.cycleDay}
              onChange={(value) =>
                d.edit((x) => ({ ...x, cycleDay: value }), ["cycleDay"])
              }
            />
          </WithUnit>
        </SettingRow>
        <SettingRow labelId={`${ids}-part`} label={t("p4.billing.partMonth")}>
          <Switch
            surface="admin"
            labelledBy={`${ids}-part`}
            checked={draft.firstPaymentPartMonth}
            onChange={(checked) =>
              d.edit(
                (x) => ({ ...x, firstPaymentPartMonth: checked }),
                ["firstPaymentPartMonth"],
              )
            }
          />
        </SettingRow>
        <SettingRow label={t("p4.billing.paidOn")}>
          <WithUnit unit={t("p4.billing.dayOfTheMonth")}>
            <NumberField
              ariaLabel={t("p4.billing.payDayLabel")}
              value={draft.payDay}
              inputMode="text"
              error={errors.payDay ?? d.server.entrepreneurPayDay}
              onChange={(value) =>
                d.edit((x) => ({ ...x, payDay: value }), ["entrepreneurPayDay"])
              }
            />
          </WithUnit>
        </SettingRow>
      </div>
    ),
  };
}
