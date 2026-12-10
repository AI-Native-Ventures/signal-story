// The Search results screen's view model (admin/Search).

/** The typed place a row opens. */
export type SearchTarget =
  | { kind: "client"; id: string }
  | { kind: "lead"; id: string }
  | { kind: "thread"; id: string };

export type SearchChipTone = "success" | "info" | "neutral" | "attention";

export type SearchRowVm = {
  /** Unique within the whole result. */
  id: string;
  title: string;
  /** The second line: where, when, who. */
  line: string;
  /** The word in the chip at the right: "Client", "Offer sent", "Chat". */
  chip: string;
  /** The chip's colour pair. Without it the chip is neutral. */
  chipTone?: SearchChipTone;
  target: SearchTarget;
};

export type SearchGroupVm = {
  kind: "clients" | "leads" | "messages";
  title: string;
  rows: SearchRowVm[];
};

export type SearchVm = {
  query: string;
  /** How many rows there are in all groups. */
  total: number;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** Groups with at least one row, in the order drawn. */
  groups: SearchGroupVm[];
};

/**
 * The model for a result: empty groups are dropped and the total is the number of rows, so the two can never disagree.
 * One pass over the rows (O(results)).
 */
export function searchVm(
  query: string,
  groups: readonly SearchGroupVm[],
  needsCount?: number,
): SearchVm {
  const kept = groups.filter((g) => g.rows.length > 0);
  let total = 0;
  for (const g of kept) total += g.rows.length;
  return { query, total, needsCount, groups: kept };
}
