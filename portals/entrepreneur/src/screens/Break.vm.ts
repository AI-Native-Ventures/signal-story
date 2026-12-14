import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Take a break (entrepreneur/Break). "For how long?" is four choices; the money line and the return day come
 * from GET /api/ss/team/break/preview?days=14 for a choice with days, and are the server's words: lessLabel is
 * the rounded label for lessCents ("About R470 less" for 46667), drawn as sent, never worked out here.
 * "Until I say" has no days, no preview and no return day.
 */
export type BreakChoiceCode = "1week" | "2weeks" | "1month" | "untilISay";

export type BreakChoice = {
  code: BreakChoiceCode;
  /** How many days the break lasts, or `null` for "Until I say". */
  days: number | null;
};

export type BreakVm = {
  frame: TeamFrameVm;
  choices: BreakChoice[];
  selected: BreakChoiceCode;
  /** The preview for the picked finite choice, or `null` for "Until I say" and while it loads. */
  preview: {
    days: number;
    /**
     * The server's cents behind `lessLabel`, carried for the wiring and logging only: the screen draws
     * `lessLabel` as sent and never computes money from these cents.
     */
    lessCents: number;
    lessLabel: string;
    returnOn: string;
  } | null;
};

/** What Pause posts to POST /api/ss/team/break. */
export type BreakSend = { code: BreakChoiceCode; days: number | null };
