import type { FunctionSlotView } from "./cofounderRecords";

export type HireChooserStep = "department" | "jobs" | "head";

/** Filled departments lead to the job step; every other state opens head hire. */
export function hireChooserStepForSlot(
  slot: FunctionSlotView | undefined,
): Exclude<HireChooserStep, "department"> {
  return slot?.state === "filled" ? "jobs" : "head";
}
