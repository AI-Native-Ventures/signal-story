import type { BrowserChromeVm } from "../BrowserShell.vm.ts";

// admin/BrowserRules: what an agent may do in the browser, the checks before a post, pace and proof. Plain data. The table
// is the golden rules file (ui-refs/fixtures/admin/browser-rules.golden.json), row for row, in its order.

/** What the rule says happens, as the golden file names it. */
export type RuleDecision =
  | "go"
  | "go_up_to_cap"
  | "ask_until_trusted"
  | "ask_always"
  | "hand_over";

export type RuleRowVm = {
  key: string;
  /** "Read a page". */
  label: string;
  /** "A lead's Facebook page, a Google listing". */
  example: string;
  decision: RuleDecision;
};

export type RulesVm = BrowserChromeVm & {
  table: RuleRowVm[];
  /** The checks made before anything is posted, in order. */
  checks: { text: string; note?: string }[];
  pace: {
    oneJobAtATime: boolean;
    /** The gap between two posts, as typed: "2 to 5" (minutes). */
    gapText: string;
    workFrom: string;
    workTo: string;
    scheduleAhead: boolean;
  };
  proof: { keep: boolean; days: number; saveLink: boolean };
};

/** What a person has changed. Only the fields that changed are present. */
export type RulesPatch = {
  pace?: {
    oneJobAtATime?: boolean;
    gapMinutes?: { min: number; max: number };
    workFrom?: string;
    scheduleAhead?: boolean;
  };
  proof?: { keep?: boolean; days?: number; saveLink?: boolean };
};

export type GapParse =
  | { min: number; max: number }
  | { error: "format" }
  | { error: "order" };

/** "2 to 5" is 2 and 5 minutes. "5 to 2" is the wrong way round; anything else is not a gap. */
export function parseGap(text: string): GapParse {
  const match = /^\s*(\d{1,3})\s+to\s+(\d{1,3})\s*$/i.exec(text);
  if (!match) return { error: "format" };
  const min = Number(match[1]);
  const max = Number(match[2]);
  if (min > max) return { error: "order" };
  return { min, max };
}
