import type { AgentName } from "@signal-story/ui";

/** How much an agent asks before it acts. */
export type TrustMode = "ask" | "spot_check" | "trusted";

/** What an agent falls back to when trust is taken back. Trusted is never a fallback. */
export type WithdrawTo = "ask" | "spot_check";

/** The two events that take trust back, each with its own switch. */
export type WithdrawOn = "changed" | "complaint";

/** One thing an agent can do on its own, and how far it is trusted to. */
export type TrustRow = {
  key: string;
  /** Whose picture sits beside it. */
  agent: AgentName;
  /** "Sending the daily list of offers". */
  label: string;
  /** A line under the label. Leave it out when `ready` says what there is to say. */
  sub?: string;
  /** What the last 30 days looked like: "22 lists, 0 changed". */
  record: string;
  /** It has earned trust: the line under the label then reads "Ready to trust". */
  ready: boolean;
  mode: TrustMode;
};

export type TrustVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  week: {
    approvals: number;
    changedByYou: number;
    changedPercent: number;
    readyToTrust: number;
    minutesPerDay: number;
  };
  rows: TrustRow[];
  /** The things that always wait for a person, in words. */
  alwaysWithAdmin: string[];
  withdrawTo: WithdrawTo;
  /** Which events take trust back. */
  withdrawOn: Record<WithdrawOn, boolean>;
};

/** The three modes, in the order the board draws them. */
export const MODES: readonly TrustMode[] = ["ask", "spot_check", "trusted"];
/** The two a withdrawal can fall back to. */
export const WITHDRAW_MODES: readonly WithdrawTo[] = ["ask", "spot_check"];
