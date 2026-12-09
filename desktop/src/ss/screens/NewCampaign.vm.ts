/** A business type a campaign can search for. */
export type BusinessTypeOption = { id: string; label: string };

/** What "Approve and start" hands over. Money is whole cents; an empty number is null. */
export type NewCampaignDraft = {
  name: string;
  typeIds: string[];
  location: string;
  target: number | null;
  fitNote: string;
  budgetCents: number | null;
  budgetApproved: boolean;
};

/** The New campaign form: the draft it starts with, and the types it can show as pills. */
export type NewCampaignVm = NewCampaignDraft & {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  typeOptions: BusinessTypeOption[];
};

/**
 * The approval gate: the campaign can start only when its maximum budget is ticked and both the prospect target and
 * the budget hold a number above zero. The server checks again; this keeps the button honest.
 */
export function canApprove(draft: NewCampaignDraft): boolean {
  return (
    draft.budgetApproved &&
    draft.target !== null &&
    draft.target > 0 &&
    draft.budgetCents !== null &&
    draft.budgetCents > 0
  );
}

/** 40000 cents as "R400". Cents show only when there are some ("R400.50"). Null is the empty field. */
export function formatRand(cents: number | null): string {
  if (cents === null) return "";
  const rand = Math.trunc(cents / 100);
  const rest = Math.abs(cents % 100);
  return rest === 0 ? `R${rand}` : `R${rand}.${String(rest).padStart(2, "0")}`;
}

/**
 * What a person typed in the budget field as whole cents: "R400", "400", "R1 250.50". Null when it is not an amount, or
 * is past what a number holds exactly (a maximum budget must not be rounded).
 */
export function parseRandToCents(text: string): number | null {
  const match = /^\s*R?\s*(\d[\d\s,]*)(?:\.(\d{1,2}))?\s*$/i.exec(text);
  if (!match) return null;
  const rand = Number((match[1] ?? "").replace(/[\s,]/g, ""));
  const cents = Number((match[2] ?? "").padEnd(2, "0"));
  const total = rand * 100 + cents;
  return Number.isSafeInteger(total) ? total : null;
}

/** What a person typed in the target field as a whole number. Null when it is empty, not a number, or not exact. */
export function parseTarget(text: string): number | null {
  const digits = text.replace(/[\s,]/g, "");
  if (!/^\d+$/.test(digits)) return null;
  const target = Number(digits);
  return Number.isSafeInteger(target) ? target : null;
}
