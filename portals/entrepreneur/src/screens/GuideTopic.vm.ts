import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * One guide topic (entrepreneur/GuideTopic), from GET /api/ss/team/guide/{id}: numbered steps in order.
 * "Yes" posts helpful: true for this topic; "No, I need help" opens the HelpSheet and posts helpful: false.
 */
export type GuideTopicVm = {
  frame: TeamFrameVm;
  id: string;
  title: string;
  steps: { title: string; body: string }[];
};
