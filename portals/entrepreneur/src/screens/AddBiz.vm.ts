import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Add a business herself (entrepreneur/AddBiz). What she types is checked by the server against the businesses it knows
 * and the stop list; the answer is `lookup`. Every answer carries `checkedNumber`, the number it was checked for: an
 * answer about another number decides nothing here, so editing the number clears the old answer until the new number
 * is checked. A stop listed number is refused with no reason: the screen never says why, and neither does the answer.
 */
export type AddBizLookup =
  /** Nothing is known about this number: she can add it. */
  | { state: "free"; checkedNumber: string }
  /** Signal Story already has this business. She can still earn the steps she wins from here, up to this share. */
  | { state: "exists"; upToPercent: number; checkedNumber: string }
  /** The number is on the stop list. */
  | { state: "stopped"; checkedNumber: string };

export type AddBizVm = {
  frame: TeamFrameVm;
  name: string;
  /** The owner's WhatsApp number as typed. */
  number: string;
  area: string;
  lookup: AddBizLookup;
};

/** What Add to my calls posts to POST /api/ss/team/calls/self-add. */
export type AddBizSend = { name: string; number: string; area: string };

/** Is this answer about the number now typed? Editing the number away from `checkedNumber` clears the old answer. */
export function lookupAppliesTo(lookup: AddBizLookup, number: string): boolean {
  return lookup.checkedNumber.trim() === number.trim();
}

/**
 * Can the business be added as it stands? All three fields filled, the number is the one the lookup checked, and
 * that answer is not stop listed. A stale answer (checked for another number) never passes.
 */
export function canAddBusiness(
  fields: AddBizSend,
  lookup: AddBizLookup,
): boolean {
  return (
    lookupAppliesTo(lookup, fields.number) &&
    lookup.state !== "stopped" &&
    fields.name.trim() !== "" &&
    fields.number.trim() !== "" &&
    fields.area.trim() !== ""
  );
}
