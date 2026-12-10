import { t } from "@signal-story/i18n";
import {
  Card,
  NumberField,
  SettingRow,
  SettingsLayout,
  Switch,
  WithUnit,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import {
  ADD_ON_IDS,
  type AddOnId,
  MID_MONTH_KEYS,
  type SettingsAddonsPatch,
  type SettingsAddonsVm,
  onKey,
  parsePriceCents,
  priceKey,
} from "./SettingsAddons.vm.ts";
import { UnsavedBar } from "./UnsavedBar.tsx";
import { ordinalDay } from "./ordinalDay.ts";
import { formatRand } from "./randFormat.ts";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/SettingsAddons: the price and on-sale switch of each add-on, and how one bought in the middle of a month is charged.
// Library parts and tokens only (scripts/ss-screen-rules.mjs). Save hands over one patch; the wiring writes one setting per
// changed key (`addonsWrites`).

export type SettingsAddonsScreenProps = {
  vm: SettingsAddonsVm;
  /**
   * Called once with everything changed since the last save, when Save is clicked and no field shows an error. The bar and
   * the edits stay until the promise resolves. Reject with a `SettingsSaveError` naming setting keys to show the server's
   * message under each field; any other rejection shows "Your changes were not saved. Try again." in the bar.
   */
  onSave?: (patch: SettingsAddonsPatch) => Promise<void> | void;
  onUndo?: () => void;
};

type Draft = {
  prices: Record<AddOnId, string>;
  on: Record<AddOnId, boolean>;
  firstChargeCoversDaysLeft: boolean;
  fullPriceFromNextCycle: boolean;
};

const toDraft = (vm: SettingsAddonsVm): Draft => {
  const prices = {} as Record<AddOnId, string>;
  const on = {} as Record<AddOnId, boolean>;
  for (const id of ADD_ON_IDS) {
    const row = vm.addOns.find((a) => a.id === id);
    prices[id] = row ? formatRand(row.priceCents) : "";
    on[id] = row?.on ?? false;
  }
  return {
    prices,
    on,
    firstChargeCoversDaysLeft: vm.midMonth.firstChargeCoversDaysLeft,
    fullPriceFromNextCycle: vm.midMonth.fullPriceFromNextCycle,
  };
};

const errorOf = (text: string) =>
  parsePriceCents(text) === undefined ? t("p4.addons.errors.price") : undefined;

/** What differs between the saved copy and the draft, with parsed values. A price that is not an amount is left out. */
function patchOf(from: Draft, to: Draft): SettingsAddonsPatch {
  const patch: SettingsAddonsPatch = {};
  const rows: NonNullable<SettingsAddonsPatch["addOns"]> = [];
  for (const id of ADD_ON_IDS) {
    const row: { id: AddOnId; priceCents?: number; on?: boolean } = { id };
    const cents = parsePriceCents(to.prices[id]);
    // The same amount typed another way ("R500" for "500") is not a change.
    if (
      to.prices[id] !== from.prices[id] &&
      cents !== undefined &&
      cents !== parsePriceCents(from.prices[id])
    )
      row.priceCents = cents;
    if (to.on[id] !== from.on[id]) row.on = to.on[id];
    if (Object.keys(row).length > 1) rows.push(row);
  }
  if (rows.length > 0) patch.addOns = rows;
  const mid: NonNullable<SettingsAddonsPatch["midMonth"]> = {};
  if (to.firstChargeCoversDaysLeft !== from.firstChargeCoversDaysLeft)
    mid.firstChargeCoversDaysLeft = to.firstChargeCoversDaysLeft;
  if (to.fullPriceFromNextCycle !== from.fullPriceFromNextCycle)
    mid.fullPriceFromNextCycle = to.fullPriceFromNextCycle;
  if (Object.keys(mid).length > 0) patch.midMonth = mid;
  return patch;
}

const CONTROLS: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-14)",
};

/** Settings, Add-ons. */
export function SettingsAddonsScreen({
  vm,
  onSave,
  onUndo,
}: SettingsAddonsScreenProps) {
  const ids = useId();
  const { draft, base, visible, saving, failure, edit, undo, save } =
    useSettingsDraft(vm, toDraft);
  const server = failure?.fields ?? {};
  const errors = Object.fromEntries(
    ADD_ON_IDS.map((id) => [id, errorOf(draft.prices[id])]),
  ) as Record<AddOnId, string | undefined>;
  const blocked = ADD_ON_IDS.some((id) => errors[id]);

  // A server message with no field on this screen to sit under still has to be said.
  const shown = new Set<string>([
    ...ADD_ON_IDS.flatMap((id) => [priceKey(id), onKey(id)]),
    MID_MONTH_KEYS.firstChargeCoversDaysLeft,
    MID_MONTH_KEYS.fullPriceFromNextCycle,
  ]);
  const unplaced =
    failure !== undefined &&
    (failure.general || Object.keys(server).some((k) => !shown.has(k)));

  const midRows = [
    {
      id: "first",
      text: t("p4.addons.midMonth.firstCharge", {
        day: ordinalDay(vm.cycleDay),
      }),
      checked: draft.firstChargeCoversDaysLeft,
      key: MID_MONTH_KEYS.firstChargeCoversDaysLeft,
      set: (d: Draft, checked: boolean): Draft => ({
        ...d,
        firstChargeCoversDaysLeft: checked,
      }),
    },
    {
      id: "full",
      text: t("p4.addons.midMonth.fullPrice", { day: ordinalDay(vm.cycleDay) }),
      checked: draft.fullPriceFromNextCycle,
      key: MID_MONTH_KEYS.fullPriceFromNextCycle,
      set: (d: Draft, checked: boolean): Draft => ({
        ...d,
        fullPriceFromNextCycle: checked,
      }),
    },
  ];

  return (
    <SettingsLayout
      active="addons"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("p4.addons.title")}
      after={
        visible ? (
          <UnsavedBar
            saveBlocked={blocked}
            saving={saving}
            failed={unplaced}
            onUndo={() => {
              undo();
              onUndo?.();
            }}
            onSave={() => {
              const patch = patchOf(base, draft);
              void save(() =>
                Object.keys(patch).length > 0 ? onSave?.(patch) : undefined,
              );
            }}
          />
        ) : undefined
      }
    >
      <Card>
        <div style={{ display: "flex", flexDirection: "column" }}>
          {ADD_ON_IDS.map((id) => {
            const name = t(`p4.addons.names.${id}`);
            const note =
              id === "person_support"
                ? t("p4.addons.notes.person_support", {
                    amount: formatRand(vm.entrepreneurEarnsCents),
                  })
                : t(`p4.addons.notes.${id}`);
            return (
              <SettingRow key={id} label={name} note={note}>
                <span style={CONTROLS}>
                  <WithUnit unit={t("p4.addons.perMonth")}>
                    <NumberField
                      ariaLabel={t("p4.addons.priceLabel", { name })}
                      value={draft.prices[id]}
                      disabled={!draft.on[id]}
                      error={errors[id] ?? server[priceKey(id)]}
                      onChange={(value) =>
                        edit(
                          (d) => ({
                            ...d,
                            prices: { ...d.prices, [id]: value },
                          }),
                          [priceKey(id)],
                        )
                      }
                    />
                  </WithUnit>
                  <Switch
                    surface="admin"
                    label={t("p4.addons.onLabel", { name })}
                    checked={draft.on[id]}
                    onChange={(checked) =>
                      edit(
                        (d) => ({ ...d, on: { ...d.on, [id]: checked } }),
                        [onKey(id)],
                      )
                    }
                  />
                </span>
              </SettingRow>
            );
          })}
        </div>
      </Card>
      <Card title={t("p4.addons.midMonth.title")}>
        <div style={{ display: "flex", flexDirection: "column" }}>
          {midRows.map((row) => (
            <SettingRow
              key={row.id}
              labelId={`${ids}-${row.id}`}
              label={row.text}
            >
              <Switch
                surface="admin"
                labelledBy={`${ids}-${row.id}`}
                checked={row.checked}
                onChange={(checked) =>
                  edit((d) => row.set(d, checked), [row.key])
                }
              />
            </SettingRow>
          ))}
        </div>
      </Card>
    </SettingsLayout>
  );
}
