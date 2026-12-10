import type { BadgeTone } from "@signal-story/ui";
import type { AgentFrameAgent } from "../AgentFrame.tsx";

// The view model of one agent's Work tab (admin/AgentWork): four figures, the three filters and the jobs under the open one.

/** The filters, in the order the board draws them. */
export type WorkTab = "today" | "held_back" | "week";
export const WORK_TABS: readonly WorkTab[] = ["today", "held_back", "week"];

export type WorkRow = {
  id: string;
  business: string;
  /** "Website and first posts". */
  job: string;
  /** "09:40" today (Africa/Johannesburg). */
  started: string;
  /** "24 min", or null while the job is still running. */
  took: string | null;
  /** How it stands: "Running", "Sent", "Held back" or "Done". */
  state: string;
  /** The badge's words when they differ from `state` ("Building" for a running Designer job). */
  badge?: string;
  tone: BadgeTone;
  /** The job the Open button goes to. */
  open: string;
};

export type WorkVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  agent: AgentFrameAgent;
  tiles: {
    jobsToday: number;
    withoutPerson: number;
    /** The held back jobs: how many, and the business named under the number. */
    heldBack: { count: number; business?: string };
    /** "26 min". */
    usualTime: string;
  };
  tab: WorkTab;
  counts: { today: number; heldBack: number; week: number };
  rows: WorkRow[];
};
