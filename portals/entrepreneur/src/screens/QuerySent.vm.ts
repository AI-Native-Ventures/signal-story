import type { StepKey } from "./ClientView.vm.ts";
import type { TeamFrameVm } from "./TeamFrame.tsx";

/** The answer after Send on the Query screen (entrepreneur/QuerySent): what happens next and what is on record now. */
export type QuerySentVm = {
  frame: TeamFrameVm;
  businessName: string;
  /** The step she asked about. */
  step: StepKey;
  /** The promise: a person looks within this many working days. */
  answerWithinDays: number;
  /** Who holds that step on the record now. `nobody` when no one does. */
  onRecord: "signal_story" | "nobody";
  /** Her call or message that she pointed at, when the record has one. */
  evidence: { on: string; minutes: number } | null;
};
