import type { IconName } from "@signal-story/ui";
import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Guide (entrepreneur/Guide), from GET /api/ss/team/guide: the topics in the server's order, each with the icon
 * the board draws for it. The ask field is hers: what she types is what the wiring sends as the question.
 */
export type GuideTopicRef = {
  id: string;
  icon: IconName;
  title: string;
};

export type GuideVm = {
  frame: TeamFrameVm;
  topics: GuideTopicRef[];
  /** What she has typed in the ask field so far. */
  query: string;
};
