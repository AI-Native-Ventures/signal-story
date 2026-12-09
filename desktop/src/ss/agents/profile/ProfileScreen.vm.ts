import type { AgentName } from "@signal-story/ui";
import type { AgentFrameAgent } from "../AgentFrame.tsx";

/** How a row of latest work ended, as a badge colour. The text carries the meaning. */
export type ResultTone = "danger" | "success" | "neutral";

/** One job in "Latest work". */
export type LatestRow = {
  id: string;
  /** The job the Open button goes to. */
  jobId: string;
  /** "09:31" today, "Yesterday" before that (Africa/Johannesburg). */
  when: string;
  business: string;
  /** "Hair salon, Vosloorus". */
  kind: string;
  /** "Held back". */
  result: string;
  tone: ResultTone;
  /** "3 h 50". */
  took: string;
  costCents: number;
};

export type ProfileVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  /** The header every one-agent page shares (name, chip, role, the On switch). */
  agent: AgentFrameAgent;
  /** The banner when the agent held something back. */
  heldBack?: { text: string; jobId: string };
  /** The figures under the header. Data, so another agent shows its own set: four generic and one its own. */
  metrics: { label: string; value: string; hint?: string }[];
  /** What it is working on right now. */
  doingNow: { business: string; place: string; what: string }[];
  /** How many jobs wait to start. */
  waiting: number;
  /** The chart's heading ("Previews a day") and what one unit is called ("previews"). Agent specific. */
  perDayTitle: string;
  perDayUnit: string;
  /** The last 14 days, oldest first, the last one today. `day` is `YYYY-MM-DD` (Africa/Johannesburg). */
  perDay: { day: string; count: number }[];
  latest: LatestRow[];
  about: {
    /** "July 2026". */
    started: string;
    instructionsVersion: number;
    /** "3 December". */
    instructionsDate: string;
    answersTo: string;
    worksWith: { agent: AgentName; why: string }[];
    canUse: string[];
    description: string;
  };
};

/** 900 cents -> "R9". */
export function rands(cents: number): string {
  const whole = String(Math.round(cents / 100));
  return `R${whole.replace(/\B(?=(\d{3})+(?!\d))/g, ",")}`;
}
