import type { AgentName } from "@signal-story/ui";

/** How one computer in the list is doing. "working" is the home computer while it beats; "standing-by" is a spare. */
export type ComputerListStatus = "working" | "standing-by" | "offline";

/** One row of the Computers table. The words in `note` and `agents` are made by the parent (they depend on the list). */
export type ComputerListRow = {
  id: string;
  name: string;
  /** Under the name's column: "Always on", "This one", or nothing. */
  note: string;
  /** What it does for the agents: "All seven", "Takes over if the office one stops". */
  agents: string;
  status: ComputerListStatus;
};

/** One of the seven agents and where it runs. `now` and `state` come from Phase 3 and are left out until then. */
export type ComputerAgentRow = {
  agent: AgentName;
  /** "Scout". */
  name: string;
  /** "Research. Finds businesses worth contacting". */
  role: string;
  /** The computer it runs on. Empty while no computer has the agents. */
  runsOn: string;
  /** What it is doing now. */
  now?: string;
  state?: "running" | "idle";
};

/**
 * The Settings, This computer screen's view model. The details card is about the computer the screen is open on.
 * Times and sizes arrive as words ("3.1 GB") so the screen holds no formatting rules.
 */
export type ComputerVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  computers: ComputerListRow[];
  /** Minutes before the spare takes over. Saved as the `computers.takeover_minutes` setting (1 to 120). */
  takeoverMinutes: number;
  /** This computer. */
  here: {
    name: string;
    online: boolean;
    awake: boolean;
    /** "1.4.2". */
    version: string;
    /** A newer app version on the canary channel: the link reads "Update to 1.4.3". */
    updateTo?: string;
    /** "~/SignalStory/builds, 3.1 GB". */
    buildsFolder: string;
    jobsWaiting: number;
    /** "Sunday, 9 hours. 6 jobs waited." Left out until the computer has been off. */
    lastOff?: string;
  };
  agents: ComputerAgentRow[];
  keepAwake: boolean;
  openAtStart: boolean;
  pluggedInOnly: boolean;
  /** Hours off before a WhatsApp message goes to the owner. */
  offHours: number;
};

/** What changed: only the fields the person edited, with parsed values. */
export type ComputerPatch = {
  takeoverMinutes?: number;
  keepAwake?: boolean;
  openAtStart?: boolean;
  pluggedInOnly?: boolean;
  offHours?: number;
};
