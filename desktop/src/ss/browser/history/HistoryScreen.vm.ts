import type { AgentName } from "@signal-story/ui";
import type { BrowserChromeVm } from "../BrowserShell.vm.ts";

// admin/BrowserRun: what the agents did in the browser on one day, and the steps of one run. Plain data.

/** Green for a run that went through, red for one that was refused or stopped. */
export type OutcomeTone = "success" | "danger";

export type HistoryRowVm = {
  id: string;
  /** "13:40". */
  time: string;
  agent: AgentName;
  /** "Scheduled 3 posts for Nomsa Beauty". */
  did: string;
  /** Where: "Meta", "Google", "Registrar". */
  site: string;
  /** How it ended: "Approved", "You edited", "From the balance", "No Instagram access", "Done". */
  outcome: string;
  outcomeTone: OutcomeTone;
};

/** One step of an open run. A picture of the step is not kept when it handed the tab over, so there is none drawn. */
export type RunStepVm = { title: string; time: string };

export type RunDetailVm = {
  /** The run's row. */
  id: string;
  title: string;
  outcome: string;
  outcomeTone: OutcomeTone;
  steps: RunStepVm[];
  took: string;
  approvedBy: string;
  savedOn: string;
  clientSees: string;
};

export type HistoryVm = BrowserChromeVm & {
  /** The day shown: "Today". */
  day: string;
  rows: HistoryRowVm[];
  open?: RunDetailVm;
};
