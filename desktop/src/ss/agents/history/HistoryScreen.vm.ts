import type { AgentFrameAgent } from "../AgentFrame.tsx";

// The view model of one agent's History tab (admin/AgentHistory): its weeks, newest first, and the changes made to its instructions.

export type HistoryWeek = {
  /** "1 December": the Monday the week starts (Africa/Johannesburg). */
  weekOf: string;
  jobs: number;
  /** Whole percent of jobs finished without a person. */
  withoutPersonPercent: number;
  heldBack: number;
  /** Whole percent of owners who paid after seeing the work. */
  paidPercent: number;
  costCents: number;
};

export type HistoryVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  agent: AgentFrameAgent;
  weeks: HistoryWeek[];
  /** "5 Dec" and what changed. */
  changes: { date: string; text: string }[];
};
