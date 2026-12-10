import type { AgentName } from "@signal-story/ui";
import type { BrowserChromeVm } from "../BrowserShell.vm.ts";

// admin/BrowserHandoff: an agent has stepped away from its tab so a person can sign in, pass a robot check or pay. The page
// in the frame is a static picture of what the person's tab shows, never a live frame.

/** The picture of the page the person is on (what a Google code page says). Text only, as drawn. */
export type HandoffPagePicture = {
  title: string;
  body: string;
  field: string;
  next: string;
};

export type HandoffVm = BrowserChromeVm & {
  /** The address in the frame's strip. */
  host: string;
  /** The agent that stepped away. */
  agent: AgentName;
  /** What the page needs: "Google wants a code from your phone". */
  needs: string;
  /** While you type, the agent sees nothing. */
  whileYouType: { agentSees: "nothing" };
  /** Pictures of this step are not kept. */
  pictures: "not_kept";
  /** What waits behind this step. */
  waiting: { count: number; label: string };
  alsoHandsOver: string[];
  page: HandoffPagePicture;
};
