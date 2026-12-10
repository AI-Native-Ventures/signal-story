/** The lines each plan lists, in the order the board draws them. */
export const PLAN_FEATURES = [
  "website",
  "posts",
  "changes",
  "daily",
  "rebrand",
] as const;
export type PlanFeatureId = (typeof PLAN_FEATURES)[number];

/** One plan card. */
export type PlanVm = {
  /** The settings key part: "plan1", so the price is `plans.plan1.price_cents`. */
  id: string;
  name: string;
  /** What it costs each month, in whole cents. */
  priceCents: number;
  /** Offered to new clients. */
  on: boolean;
  /** How many clients are on it now. Live: it never counts as an edit. */
  clients: number;
  features: Record<PlanFeatureId, boolean>;
};

/** Who a new price reaches. */
export type PriceAppliesTo = "newClients" | "everyone";

/** The Settings, Plans and prices screen's view model. */
export type SettingsPlansVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  plans: PlanVm[];
  /** What a client pays to buy the website when cancelling, in cents (`plans.buyout_cents`). */
  buyoutCents: number;
  /** One-off fee when a client joins, in cents (`plans.setup_fee_cents`). */
  setupFeeCents: number;
  priceAppliesTo: PriceAppliesTo;
};

/**
 * What changed, by setting key: only the keys the person edited, each with its new value (money in whole cents). Each pair is
 * one `PUT /api/ss/settings/{key}`. `plans.plan1.price_cents` is 55000 for R550.
 */
export type SettingsPlansPatch = Record<string, string | number | boolean>;
