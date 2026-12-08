import type { FunctionId, FunctionSlotView } from "./cofounderRecords";
import { companyMapPartHasJobs } from "./functions";

/** What pressing a part on the company map does. */
export type CompanyMapPartClickAction =
  /** Sales: the arm of jobs opens (or closes) around the part. */
  | { kind: "toggle-jobs" }
  /** A part with a head: open the direct chat with that person. */
  | { kind: "open-head-chat"; headPubkey: string }
  /** No head to talk to: show who covers the part and the hire step, if any. */
  | { kind: "show-card" };

/**
 * One rule for the desktop board and the phone map, so pointer, keyboard and
 * touch always agree. The four parts without jobs are people: pressing one opens
 * the chat with its head. Two cases keep the card instead, because a chat
 * would hide the only way forward (repo rule 6):
 *  - no head yet (hire one, or see that Scout covers it);
 *  - a hired head that did not start (the card carries "Retry start").
 */
export function companyMapPartClickAction(input: {
  functionId: FunctionId;
  slot: FunctionSlotView;
  headStartFailed?: boolean;
}): CompanyMapPartClickAction {
  if (companyMapPartHasJobs(input.functionId)) return { kind: "toggle-jobs" };
  const { slot } = input;
  if (slot.state === "filled" && slot.leadPubkey && !input.headStartFailed) {
    return { kind: "open-head-chat", headPubkey: slot.leadPubkey };
  }
  return { kind: "show-card" };
}
