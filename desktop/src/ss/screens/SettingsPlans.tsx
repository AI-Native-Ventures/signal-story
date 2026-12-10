import { t } from "@signal-story/i18n";
import {
  Card,
  ChoicePill,
  HairlineRow,
  NumberField,
  Notice,
  SettingsLayout,
  Switch,
  TextField,
  WithUnit,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import { formatRand, parseRand } from "../shared/money.ts";
import {
  PLAN_FEATURES,
  type PlanFeatureId,
  type PlanVm,
  type PriceAppliesTo,
  type SettingsPlansPatch,
  type SettingsPlansVm,
} from "./SettingsPlans.vm.ts";
import { UnsavedBar } from "./UnsavedBar.tsx";
import { isForbiddenError } from "./settingsSave.ts";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/Settings: Plans and prices. Two plan cards, what a cancelling client pays to buy the website, the setup fee and
// who a new price reaches. Library components throughout; the frame is the library's SettingsLayout.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SettingsPlansScreenProps = {
  vm: SettingsPlansVm;
  /**
   * Called once with everything changed since the last save, keyed by setting key (`plans.plan1.price_cents`: 55000), when
   * Save is clicked and no field shows an error. The bar and the edits stay until the promise resolves. Reject with a
   * `SettingsSaveError` to show the server's message under each field it names, with an error that has `status: 403` to show
   * the "not allowed" banner, or with anything else for "Your changes were not saved. Try again." in the bar.
   */
  onSave?: (patch: SettingsPlansPatch) => Promise<void> | void;
  onUndo?: () => void;
};

type PlanDraft = {
  name: string;
  /** As typed: "R500". */
  price: string;
  on: boolean;
  features: Record<PlanFeatureId, boolean>;
};

/** The saved settings, as the person edits them. Nothing live (the client counts) belongs here. */
type Draft = {
  plans: Record<string, PlanDraft>;
  buyout: string;
  setupFee: string;
  appliesTo: PriceAppliesTo;
};

const toDraft = (vm: SettingsPlansVm): Draft => ({
  plans: Object.fromEntries(
    vm.plans.map((plan) => [
      plan.id,
      {
        name: plan.name,
        price: formatRand(plan.priceCents),
        on: plan.on,
        features: plan.features,
      },
    ]),
  ),
  buyout: formatRand(vm.buyoutCents),
  setupFee: formatRand(vm.setupFeeCents),
  appliesTo: vm.priceAppliesTo,
});

/** A price is whole rand: the boards, and the part-month rounding, work in rand. */
function wholeRand(text: string, min: 0 | 1): number | undefined {
  const cents = parseRand(text);
  if (cents === undefined || cents % 100 !== 0) return undefined;
  return cents >= min * 100 ? cents : undefined;
}

const priceKey = (id: string) => `plans.${id}.price_cents`;
const nameKey = (id: string) => `plans.${id}.name`;
const onKey = (id: string) => `plans.${id}.on`;
const featureKey = (id: string, feature: PlanFeatureId) =>
  `plans.${id}.features.${feature}`;
const BUYOUT_KEY = "plans.buyout_cents";
const SETUP_KEY = "plans.setup_fee_cents";
const APPLIES_KEY = "plans.price_applies_to";
const APPLIES_VALUE: Record<PriceAppliesTo, string> = {
  newClients: "new_clients",
  everyone: "everyone",
};

/** The message under each field that fails the checks, by setting key. */
function errorsOf(draft: Draft): Record<string, string> {
  const errors: Record<string, string> = {};
  for (const [id, plan] of Object.entries(draft.plans)) {
    if (plan.name.trim() === "")
      errors[nameKey(id)] = t("settingsPlans.errors.name");
    if (wholeRand(plan.price, 1) === undefined)
      errors[priceKey(id)] = t("settingsPlans.errors.price");
  }
  if (wholeRand(draft.buyout, 1) === undefined)
    errors[BUYOUT_KEY] = t("settingsPlans.errors.price");
  if (wholeRand(draft.setupFee, 0) === undefined)
    errors[SETUP_KEY] = t("settingsPlans.errors.setupFee");
  return errors;
}

/** What differs between two drafts, by setting key, with parsed values. A field that fails its check is left out. */
function patchOf(from: Draft, to: Draft): SettingsPlansPatch {
  const patch: SettingsPlansPatch = {};
  const errors = errorsOf(to);
  for (const [id, plan] of Object.entries(to.plans)) {
    const was = from.plans[id];
    if (!was) continue;
    if (plan.name !== was.name && !errors[nameKey(id)])
      patch[nameKey(id)] = plan.name.trim();
    const price = wholeRand(plan.price, 1);
    if (plan.price !== was.price && price !== undefined)
      patch[priceKey(id)] = price;
    if (plan.on !== was.on) patch[onKey(id)] = plan.on;
    for (const feature of PLAN_FEATURES) {
      if (plan.features[feature] !== was.features[feature])
        patch[featureKey(id, feature)] = plan.features[feature];
    }
  }
  const buyout = wholeRand(to.buyout, 1);
  if (to.buyout !== from.buyout && buyout !== undefined)
    patch[BUYOUT_KEY] = buyout;
  const setup = wholeRand(to.setupFee, 0);
  if (to.setupFee !== from.setupFee && setup !== undefined)
    patch[SETUP_KEY] = setup;
  if (to.appliesTo !== from.appliesTo)
    patch[APPLIES_KEY] = APPLIES_VALUE[to.appliesTo];
  return patch;
}

const COLUMN: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
};
const PLANS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-start",
  gap: "var(--ss-space-16)",
};
const PLAN: CSSProperties = { flex: "1 1 360px", minWidth: 0 };
const PLAN_HEAD: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-10)",
};
const CLIENTS: CSSProperties = {
  fontSize: "var(--ss-type-admin-th-size)",
  fontWeight: "var(--ss-type-admin-th-weight)",
  color: "var(--ss-color-muted)",
};
const FIELDS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-12)",
};
const NAME_FIELD: CSSProperties = { flex: "1 1 240px", minWidth: 0 };
const PRICE_FIELD: CSSProperties = {
  ...COLUMN,
  flex: "0 0 140px",
  gap: "var(--ss-space-6)",
};
const FIELD_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const OPTION_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
};
const OPTION_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
// A fieldset names the group of pills; reset to a plain flex row so it draws like the board's div.
const PILLS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
  minWidth: 0,
  margin: 0,
  padding: 0,
  border: 0,
};

/** Settings, Plans and prices. */
export function SettingsPlansScreen({
  vm,
  onSave,
  onUndo,
}: SettingsPlansScreenProps) {
  const ids = useId();
  const { draft, base, visible, saving, failure, edit, undo, save } =
    useSettingsDraft(vm, toDraft);
  const [forbidden, setForbidden] = useState(false);
  const errors = errorsOf(draft);
  const server = failure?.fields ?? {};

  /** An edit takes the "not allowed" banner away, as it takes the server's field messages. */
  const change = (
    update: (d: Draft) => Draft,
    clears: readonly string[] = [],
  ) => {
    setForbidden(false);
    edit(update, clears);
  };
  const changePlan = (
    id: string,
    update: (plan: PlanDraft) => PlanDraft,
    clears: readonly string[] = [],
  ) =>
    change(
      (d) => ({
        ...d,
        plans: { ...d.plans, [id]: update(d.plans[id] as PlanDraft) },
      }),
      clears,
    );

  const shownKeys = new Set<string>([
    BUYOUT_KEY,
    SETUP_KEY,
    ...vm.plans.flatMap((p) => [priceKey(p.id), nameKey(p.id)]),
  ]);
  const unplaced =
    failure !== undefined &&
    !forbidden &&
    (failure.general || Object.keys(server).some((k) => !shownKeys.has(k)));

  const blocked = Object.keys(errors).length > 0;

  const planCard = (plan: PlanVm) => {
    const mine = draft.plans[plan.id] as PlanDraft;
    return (
      <div key={plan.id} style={PLAN}>
        <Card>
          <div style={PLAN_HEAD}>
            <span style={CLIENTS}>
              {plan.clients === 1
                ? t("settingsPlans.clientsOne")
                : t("settingsPlans.clients", { count: plan.clients })}
            </span>
            <Switch
              surface="admin"
              label={t("settingsPlans.onLabel", { name: mine.name })}
              checked={mine.on}
              onChange={(on) => changePlan(plan.id, (p) => ({ ...p, on }))}
            />
          </div>
          <div style={FIELDS}>
            <div style={NAME_FIELD}>
              <TextField
                label={t("settingsPlans.name")}
                value={mine.name}
                error={errors[nameKey(plan.id)] ?? server[nameKey(plan.id)]}
                onChange={(name) =>
                  changePlan(plan.id, (p) => ({ ...p, name }), [
                    nameKey(plan.id),
                  ])
                }
              />
            </div>
            <div style={PRICE_FIELD}>
              <span style={FIELD_LABEL}>{t("settingsPlans.price")}</span>
              <WithUnit>
                <NumberField
                  width={mine.price.length > 4 ? 120 : 64}
                  inputMode="text"
                  ariaLabel={t("settingsPlans.priceLabel", { name: mine.name })}
                  value={mine.price}
                  error={errors[priceKey(plan.id)] ?? server[priceKey(plan.id)]}
                  onChange={(price) =>
                    changePlan(plan.id, (p) => ({ ...p, price }), [
                      priceKey(plan.id),
                    ])
                  }
                />
              </WithUnit>
            </div>
          </div>
          <div style={COLUMN}>
            {PLAN_FEATURES.map((feature) => {
              const labelId = `${ids}-${plan.id}-${feature}`;
              return (
                <HairlineRow key={feature} surface="admin">
                  <span id={labelId}>
                    {t(`settingsPlans.features.${feature}`)}
                  </span>
                  <Switch
                    surface="admin"
                    labelledBy={labelId}
                    checked={mine.features[feature]}
                    onChange={(on) =>
                      changePlan(plan.id, (p) => ({
                        ...p,
                        features: { ...p.features, [feature]: on },
                      }))
                    }
                  />
                </HairlineRow>
              );
            })}
          </div>
        </Card>
      </div>
    );
  };

  const money = (
    key: string,
    value: string,
    set: (d: Draft, text: string) => Draft,
    ariaLabel: string,
  ) => (
    <WithUnit>
      <NumberField
        width={value.length > 4 ? 120 : 64}
        inputMode="text"
        ariaLabel={ariaLabel}
        value={value}
        error={errors[key] ?? server[key]}
        onChange={(text) => change((d) => set(d, text), [key])}
      />
    </WithUnit>
  );

  return (
    <SettingsLayout
      active="plans"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("settingsPlans.title")}
      after={
        <>
          {forbidden ? (
            <Notice surface="admin" tone="danger">
              {t("settingsPlans.forbidden")}
            </Notice>
          ) : null}
          {visible ? (
            <UnsavedBar
              saveBlocked={blocked}
              saving={saving}
              failed={unplaced}
              onUndo={() => {
                setForbidden(false);
                undo();
                onUndo?.();
              }}
              onSave={() => {
                const patch = patchOf(base, draft);
                setForbidden(false);
                void save(async () => {
                  if (Object.keys(patch).length === 0) return;
                  try {
                    await onSave?.(patch);
                  } catch (error) {
                    setForbidden(isForbiddenError(error));
                    throw error;
                  }
                });
              }}
            />
          ) : null}
        </>
      }
    >
      <div style={PLANS}>{vm.plans.map(planCard)}</div>
      <Card>
        <div style={OPTION_ROW}>
          <span style={OPTION_LABEL}>{t("settingsPlans.buyout")}</span>
          {money(
            BUYOUT_KEY,
            draft.buyout,
            (d, buyout) => ({ ...d, buyout }),
            t("settingsPlans.buyoutLabel"),
          )}
        </div>
        <div style={OPTION_ROW}>
          <span style={OPTION_LABEL}>{t("settingsPlans.setupFee")}</span>
          {money(
            SETUP_KEY,
            draft.setupFee,
            (d, setupFee) => ({ ...d, setupFee }),
            t("settingsPlans.setupFeeLabel"),
          )}
        </div>
        <div style={OPTION_ROW}>
          <span id={`${ids}-applies`} style={OPTION_LABEL}>
            {t("settingsPlans.appliesTo")}
          </span>
          <fieldset aria-labelledby={`${ids}-applies`} style={PILLS}>
            {(["newClients", "everyone"] as const).map((option) => (
              <ChoicePill
                key={option}
                surface="admin"
                selected={draft.appliesTo === option}
                onChange={() => change((d) => ({ ...d, appliesTo: option }))}
              >
                {t(`settingsPlans.applies.${option}`)}
              </ChoicePill>
            ))}
          </fieldset>
        </div>
      </Card>
    </SettingsLayout>
  );
}
