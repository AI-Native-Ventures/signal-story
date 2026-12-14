import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Leave Signal Story (entrepreneur/Leave), from GET /api/ss/team/leave/preview: what stops on her last day and
 * the final payout. She writes why she is leaving; Leave only acts with a reason, and asks once more in a modal.
 * Stay posts nothing.
 */
export type LeaveVm = {
  frame: TeamFrameVm;
  /** Her commission a month now, in whole cents, and from how many clients. */
  commissionCents: number;
  clientCount: number;
  /** The supported client who moves to someone else, by business name. */
  supportBusinessName: string;
  /** A plain day in the month of the final payout, and the day it pays on. */
  finalMonth: string;
  finalPayDate: string;
  /** What she has typed as her reason so far. */
  reason: string;
};

/** What the modal's Leave posts to POST /api/ss/team/me/leave. */
export type LeaveSend = { reason: string };
