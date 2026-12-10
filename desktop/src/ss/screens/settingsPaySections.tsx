import { t } from "@signal-story/i18n";
import { AgentPortrait } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { formatPercent } from "./entrepreneursMoney.ts";
import type { FormSectionSpec, SettingValue } from "./settingsForm.ts";

// The cards of Settings, Commission and billing, as data. The commission, support and payday rows are this phase's keys; the
// billing and tell-a-friend rows read keys that Phases 3 and 4 register, so each stays disabled while its key is missing.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const WHO: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};

const STEP_KEYS = [
  "commission.step_bps.brought_in",
  "commission.step_bps.got_yes",
  "commission.step_bps.got_payment",
] as const;

/** A whole number out of the saved settings, for the words that quote one (72 hours, the 25th). */
function whole(
  values: Readonly<Record<string, SettingValue | undefined>>,
  key: string,
): number | undefined {
  const v = values[key];
  return typeof v === "number" ? v : undefined;
}

/** The Commission and billing settings page's cards. `values` quote read only settings in the hints. */
export function settingsPaySections(
  values: Readonly<Record<string, SettingValue | undefined>>,
): FormSectionSpec[] {
  const hours = whole(values, "outreach.ignored_hours");
  return [
    {
      id: "commission",
      title: t("settingsPay.commission.title"),
      summary: (read) => {
        let sum = 0;
        for (const key of STEP_KEYS) {
          const v = read(key);
          if (typeof v !== "number") return t("settingsPay.commission.noTotal");
          sum += v;
        }
        return t("settingsPay.commission.total", {
          percent: formatPercent(sum),
        });
      },
      rows: [
        {
          kind: "percent",
          key: STEP_KEYS[0],
          label: t("settingsPay.commission.broughtIn"),
          unit: "%",
          min: 0,
          max: 100,
        },
        {
          kind: "percent",
          key: STEP_KEYS[1],
          label: t("settingsPay.commission.gotYes"),
          note:
            hours === undefined
              ? undefined
              : t("settingsPay.commission.gotYesNote", { hours }),
          unit: "%",
          min: 0,
          max: 100,
        },
        {
          kind: "percent",
          key: STEP_KEYS[2],
          label: t("settingsPay.commission.gotPayment"),
          note:
            hours === undefined
              ? undefined
              : t("settingsPay.commission.gotPaymentNote", { hours }),
          unit: "%",
          min: 0,
          max: 100,
        },
        {
          kind: "choice",
          key: "commission.base",
          label: t("settingsPay.commission.base"),
          options: [
            { value: "joined", label: t("settingsPay.commission.joined") },
            { value: "plan_only", label: t("settingsPay.commission.planOnly") },
          ],
        },
        {
          kind: "choice",
          key: "commission.upgrades",
          label: t("settingsPay.commission.upgrades"),
          note: t("settingsPay.commission.upgradesNote"),
          options: [
            {
              value: "with_support",
              label: t("settingsPay.commission.withSupport"),
            },
            { value: "never", label: t("settingsPay.commission.never") },
          ],
        },
        {
          kind: "choice",
          key: "commission.paid",
          label: t("settingsPay.commission.paid"),
          options: [
            {
              value: "every_month",
              label: t("settingsPay.commission.everyMonth"),
            },
            {
              value: "first_month_only",
              label: t("settingsPay.commission.firstMonthOnly"),
            },
          ],
        },
      ],
    },
    {
      id: "support",
      title: t("settingsPay.support.title"),
      rows: [
        {
          kind: "money",
          key: "addons.person_support_cents",
          label: t("settingsPay.support.clientPays"),
          unit: t("settingsPay.support.perMonth"),
        },
        {
          kind: "money",
          key: "support.pay_cents",
          label: t("settingsPay.support.earns"),
          unit: t("settingsPay.support.perMonth"),
        },
        {
          kind: "fixed",
          id: "fallback",
          label: t("settingsPay.support.everyoneElse"),
          value: (
            <span style={WHO}>
              <AgentPortrait agent="success" size={32} decorative />
              {t("settingsPay.support.success")}
            </span>
          ),
        },
      ],
    },
    {
      id: "billing",
      title: t("settingsPay.billing.title"),
      rows: [
        {
          kind: "number",
          key: "billing.cycle_day",
          label: t("settingsPay.billing.payDay"),
          note: (read) => {
            const day = read("billing.cycle_day");
            return typeof day === "number" ? cycleNote(day) : undefined;
          },
          unit: t("settingsPay.billing.ofTheMonth"),
          min: 1,
          max: 28,
        },
        {
          kind: "switch",
          key: "billing.first_payment_part_month",
          label: t("settingsPay.billing.firstPart"),
        },
        {
          kind: "number",
          key: "payouts.day",
          label: t("settingsPay.billing.paidOn"),
          unit: t("settingsPay.billing.dayOfTheMonth"),
          zeroLabel: t("settingsPay.billing.last"),
          min: 0,
          max: 28,
        },
      ],
    },
    {
      id: "friend",
      title: t("settingsPay.friend.title"),
      rows: [
        {
          kind: "percent",
          key: "referrals.friend_bps",
          label: t("settingsPay.friend.earn"),
          unit: t("settingsPay.friend.ofFirstMonth"),
          min: 0,
          max: 100,
        },
        {
          kind: "switch",
          key: "referrals.take_off_payments",
          label: t("settingsPay.friend.takenOff"),
        },
      ],
    },
  ];
}

/** "A cycle runs from the 26th to the 25th", worked out from the pay day. */
function cycleNote(day: number): string {
  return t("settingsPay.billing.cycleNote", {
    from: ordinal(day === 28 ? 1 : day + 1),
    to: ordinal(day),
  });
}

function ordinal(n: number): string {
  const rest = n % 100;
  if (rest >= 11 && rest <= 13) return `${n}th`;
  switch (n % 10) {
    case 1:
      return `${n}st`;
    case 2:
      return `${n}nd`;
    case 3:
      return `${n}rd`;
    default:
      return `${n}th`;
  }
}
