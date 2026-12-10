import type { AgentName } from "@signal-story/ui";

// admin/AgentProblem: an agent has stopped and says why. Plain data; the screen draws it.

export type ProblemVm = {
  /** The nav's "Needs a person" count. */
  needsCount: number;
  agent: AgentName;
  /** "Designer has stopped". */
  headline: string;
  /** Why, in a sentence. */
  reason: string;
  /** "Today, 10:12". */
  since: string;
  /** What is held up: "2 clients going live". */
  waitingBecause: string;
  /** The button that fixes it: its words and where it goes. */
  fix: { label: string; href: string };
  /** The other agents carry on. */
  everythingElse: "still_running";
};
