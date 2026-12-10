// admin/SettingsAddons: what each add-on costs and whether it is on sale, and how an add-on bought mid-month is charged.
// Plain data. Money is whole cents.

/** The add-on codes, in the order the board lists them. They are ss_addons.kind. */
export type AddOnId =
  | "posting"
  | "google_care"
  | "whatsapp_assistant"
  | "menu_orders"
  | "person_support"
  | "ads";

export const ADD_ON_IDS: readonly AddOnId[] = [
  "posting",
  "google_care",
  "whatsapp_assistant",
  "menu_orders",
  "person_support",
  "ads",
];

export type AddOnVm = {
  id: AddOnId;
  /** What a client pays each month, in cents. */
  priceCents: number;
  /** On sale. Ads are off until the owner turns them on. */
  on: boolean;
};

export type SettingsAddonsVm = {
  /** The unsaved bar shows on first paint (the board draws it). The first edit, Undo or Save hands over to the screen. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** One row per add-on, any order: the screen draws them in board order. */
  addOns: AddOnVm[];
  /** What the entrepreneur earns each month from "A person for support", in cents (the row's note says so). */
  entrepreneurEarnsCents: number;
  /** billing.cycle_day: the day of the month everyone pays (1 to 28). The mid-month card's words name it ("the 25th"). */
  cycleDay: number;
  midMonth: {
    /** The first charge covers only the days left to the cycle day. */
    firstChargeCoversDaysLeft: boolean;
    /** The full price starts from the next cycle day. */
    fullPriceFromNextCycle: boolean;
  };
};

/** What changed: only the add-ons and switches the person edited, with parsed values. */
export type SettingsAddonsPatch = {
  addOns?: { id: AddOnId; priceCents?: number; on?: boolean }[];
  midMonth?: {
    firstChargeCoversDaysLeft?: boolean;
    fullPriceFromNextCycle?: boolean;
  };
};

/** One setting to write: the key and the new value. The wiring sends one PUT /api/ss/settings/{key} {value} for each. */
export type SettingWrite = { key: string; value: number | boolean | number[] };

/** The setting that holds an add-on's monthly price in cents. We post for you has its own key; the rest are `addons.<id>_cents`. */
export const priceKey = (id: AddOnId) =>
  id === "posting" ? "addons.posting.price_cents" : `addons.${id}_cents`;
/** The setting that puts an add-on on sale (`addons.ads_enabled` is the one the server registers today). */
export const onKey = (id: AddOnId) => `addons.${id}_enabled`;
export const MID_MONTH_KEYS = {
  firstChargeCoversDaysLeft: "addons.first_charge_part_month",
  fullPriceFromNextCycle: "addons.full_price_next_cycle",
} as const;

/** A patch as the settings to write, one per changed key, in board order. */
export function addonsWrites(patch: SettingsAddonsPatch): SettingWrite[] {
  const writes: SettingWrite[] = [];
  for (const row of patch.addOns ?? []) {
    if (row.priceCents !== undefined)
      writes.push({ key: priceKey(row.id), value: row.priceCents });
    if (row.on !== undefined)
      writes.push({ key: onKey(row.id), value: row.on });
  }
  const mid = patch.midMonth;
  if (mid?.firstChargeCoversDaysLeft !== undefined)
    writes.push({
      key: MID_MONTH_KEYS.firstChargeCoversDaysLeft,
      value: mid.firstChargeCoversDaysLeft,
    });
  if (mid?.fullPriceFromNextCycle !== undefined)
    writes.push({
      key: MID_MONTH_KEYS.fullPriceFromNextCycle,
      value: mid.fullPriceFromNextCycle,
    });
  return writes;
}

/**
 * A price as typed ("550", "R550", "R1,250", "R550.50") in whole cents, or undefined when it is not an amount. Integer
 * reading only: the rand and the cents are read apart, nothing is multiplied as a fraction.
 */
export function parsePriceCents(text: string): number | undefined {
  const m = /^R?\s*(\d{1,3}(?:,\d{3})+|\d{1,6})(?:\.(\d{1,2}))?$/i.exec(
    text.trim(),
  );
  if (!m) return undefined;
  const rand = Number((m[1] ?? "").replace(/,/g, ""));
  const cents = m[2] === undefined ? 0 : Number(m[2].padEnd(2, "0"));
  return rand * 100 + cents;
}
