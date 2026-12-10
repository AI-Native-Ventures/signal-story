import type { AgentName, BadgeTone } from "@signal-story/ui";

// The view model of one job (admin/Job): what it was, the steps the agent took, and the facts about the run.

export type JobStep = {
  /** "Read her Google listing". */
  label: string;
  /** The line under it. */
  detail: string;
  minutes: number;
  /** The step flagged a problem: it draws the "!" marker instead of the tick. */
  warn: boolean;
};

/** What a person can do from the page, in the order the board draws them. */
export type JobAction = "open_preview" | "run_again";

export type JobVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  /** The agent the job belongs to: the trail above the title names it. */
  agent: { id: AgentName; name: string };
  /** "Website and first posts, Zodwa Hair Studio". */
  title: string;
  /** How the job ended ("Held back") and the badge's colour. */
  state: string;
  stateTone: BadgeTone;
  steps: JobStep[];
  facts: {
    /** "Today, 08:30" (Africa/Johannesburg). */
    started: string;
    /** "31 minutes". */
    took: string;
    costCents: number;
    ranOn: string;
    askedBy: string;
    /** The tools it used. */
    used: string[];
  };
  actions: JobAction[];
};
