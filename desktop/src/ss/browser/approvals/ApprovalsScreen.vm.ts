import type { AgentName } from "@signal-story/ui";
import type { BrowserChromeVm } from "../BrowserShell.vm.ts";

// admin/BrowserApprovals: what the agents are waiting on you for. Plain data; the screen draws it.

/** The figures over the groups. */
export type ApprovalsStats = {
  /** Everything waiting. */
  waiting: number;
  /** Posts among them, for next week. */
  posts: number;
  /** Clients those posts are for. */
  clients: number;
  /** How long the oldest has waited. */
  oldestMinutes: number;
  /** Of the last 30 days, the share you approved without a change. */
  approvedNoChangePercent: number;
};

/** One client's week of posts, ready for Publisher to schedule. `id` is the approval's id. */
export type ApprovalCardVm = {
  id: string;
  client: string;
  initials: string;
  /** Where and when: "Facebook, 15:00". Says so when something is missing. */
  where: string;
  /** The days it posts, one picture each: "Mon", "Wed", "Fri". */
  days: string[];
  checksPassed: number;
};

export type SchedulePostsGroupVm = {
  kind: "schedule_posts";
  id: string;
  agent: AgentName;
  /** "Meta Business Suite". */
  site: string;
  cards: ApprovalCardVm[];
};

/** A reply to a Google review, waiting for you. `approvalId` is the approval's id. */
export type AnswerReviewGroupVm = {
  kind: "answer_review";
  id: string;
  agent: AgentName;
  site: string;
  approvalId: string;
  client: string;
  /** The business owner, as the "Ask <name> first" button says it. */
  owner: string;
  reviewer: string;
  stars: number;
  review: string;
  reply: string;
};

export type ApprovalsGroupVm = SchedulePostsGroupVm | AnswerReviewGroupVm;

export type ApprovalsVm = BrowserChromeVm & {
  stats: ApprovalsStats;
  groups: ApprovalsGroupVm[];
};

/** A wait in minutes as whole hours and minutes (the screen words it). */
export function splitMinutes(minutes: number): {
  hours: number;
  minutes: number;
} {
  const whole = Math.max(0, Math.round(minutes));
  return { hours: Math.floor(whole / 60), minutes: whole % 60 };
}
