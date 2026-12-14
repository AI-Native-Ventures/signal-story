import type { StepKey } from "./ClientView.vm.ts";
import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Ask about a commission (entrepreneur/Query): she thinks a step is missing from her record on one client and tells
 * Signal Story what happened. A person decides; nothing here changes the record.
 */
export type QueryVm = {
  frame: TeamFrameVm;
  businessId: string;
  businessName: string;
  /** Her share on the client now, as a whole percent. */
  percent: number;
  /** The step that starts picked, or `null` when she has not picked one. */
  step: StepKey | null;
  /** What she has typed so far. */
  text: string;
};

/** What Send posts to POST /api/ss/team/clients/{businessId}/queries. */
export type QuerySend = { step: StepKey; text: string };

/** Send needs a step and at least this many characters (spaces at the ends do not count). */
export const QUERY_MIN_CHARACTERS = 10;

/** Can the query be sent as it stands? */
export function canSendQuery(step: StepKey | null, text: string): boolean {
  return step !== null && text.trim().length >= QUERY_MIN_CHARACTERS;
}
