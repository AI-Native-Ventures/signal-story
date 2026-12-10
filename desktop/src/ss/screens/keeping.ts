import { t } from "@signal-story/i18n";
import type { BadgeTone } from "@signal-story/ui";

// The parts of the Keeping clients admin screens (Clients, Client, Requests, Setup) that more than one of them needs:
// the words the server's enums become, the money and age formats, and the pager shape. Pure data and functions, no markup.

/** The payment states the server sends (paid, failed_n, due_tomorrow, cancelling, paused, taken_down). */
export type PaymentState =
  | "paid"
  | "failed"
  | "dueTomorrow"
  | "cancelling"
  | "paused"
  | "takenDown";

export type PaymentVm = {
  state: PaymentState;
  /** How many payments failed, for `failed` ("Failed twice" is 2). */
  failures?: number;
};

/** The add-ons a client can have. The words are ours, so the server sends the id. */
export type AddOnId = "personSupport" | "googleCare" | "wePost" | "menuOrders";

/** Who brought a client in: a person, or the way they came. */
export type BroughtInVm =
  | { kind: "person"; name: string }
  | { kind: "source"; source: "offer" | "website" | "friend" };

/** The keyset pager of a list. The cursors belong to the server: the screen hands back the one for the direction pressed. */
export type PageVm = {
  /** 1-based position of the first and last row on this page, and the number of rows in all. */
  from: number;
  to: number;
  total: number;
  hasPrevious: boolean;
  hasNext: boolean;
  previousCursor: string | null;
  nextCursor: string | null;
};

const PAYMENT_TONE: Record<PaymentState, BadgeTone> = {
  paid: "success",
  failed: "danger",
  dueTomorrow: "neutral",
  cancelling: "attention",
  paused: "attention",
  takenDown: "danger",
};

export function paymentTone(payment: PaymentVm): BadgeTone {
  return PAYMENT_TONE[payment.state];
}

/** The payment words: a state from the server's enum through the catalogue, never a date read by the screen. */
export function paymentLabel(payment: PaymentVm): string {
  if (payment.state === "failed") {
    const times = payment.failures ?? 1;
    if (times === 1) return t("keeping.payment.failed.one");
    if (times === 2) return t("keeping.payment.failed.two");
    return t("keeping.payment.failed.other", { count: times });
  }
  return t(`keeping.payment.${payment.state}`);
}

export function addOnLabel(id: AddOnId): string {
  return t(`keeping.addOns.${id}`);
}

export function broughtInLabel(by: BroughtInVm): string {
  return by.kind === "person" ? by.name : t(`keeping.sources.${by.source}`);
}

/**
 * Whole cents as rand: 150000 is "R1,500", 48333 is "R483.33". Integer arithmetic only, so no money goes through a float.
 * A null amount (the admin may not see revenue) is an empty string, so the cell stays empty.
 */
export function formatRand(cents: number | null): string {
  if (cents === null) return "";
  const rand = (cents - (cents % 100)) / 100;
  const rest = cents % 100;
  const whole = new Intl.NumberFormat("en-US").format(rand);
  return rest === 0
    ? `R${whole}`
    : `R${whole}.${String(rest).padStart(2, "0")}`;
}

const plural = new Intl.PluralRules("en");

/**
 * How long ago, from seconds the server counted: "20 min", "1 hour", "3 hours", "1 day". Under an hour is minutes (never less
 * than 1), under a day is hours, then days. Plural keys per unit; the screen never reads a clock.
 */
export function formatAge(seconds: number): string {
  if (seconds < 3600) {
    return t("keeping.age.minutes", {
      count: Math.max(1, Math.floor(seconds / 60)),
    });
  }
  if (seconds < 86400) {
    const count = Math.floor(seconds / 3600);
    return t(`keeping.age.hours.${plural.select(count)}`, { count });
  }
  const count = Math.floor(seconds / 86400);
  return t(`keeping.age.days.${plural.select(count)}`, { count });
}

const whole = new Intl.NumberFormat("en-US");

/** "1 to 8 of 42". */
export function pagerRange(page: PageVm): string {
  return t("keeping.pager.range", {
    from: whole.format(page.from),
    to: whole.format(page.to),
    total: whole.format(page.total),
  });
}
