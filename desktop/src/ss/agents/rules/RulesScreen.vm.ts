import type { AgentFrameAgent } from "../AgentFrame.tsx";

// The view model of one agent's Instructions and limits page (admin/AgentRules), and the pure rules for editing a copy of it.
// The screen keeps the draft a person is editing (useSettingsDraft, as the Settings screens do), applies each edit with
// `applyChange`, and asks `validate` what is wrong with it. Nothing in this file keeps state.

/** How far an agent may go with one thing. */
export type Level = "alone" | "ask_first" | "never";

/** The levels in the order the board draws them. */
export const LEVELS: readonly Level[] = ["alone", "ask_first", "never"];

/** What can be wrong with a field. The screen says each in its own words. */
export type RulesError = "empty" | "tooLong" | "numbersOnly";

/** The most characters one instruction may have. */
export const INSTRUCTION_MAX = 500;

export type RulesVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  /** The header every one-agent page shares. */
  agent: AgentFrameAgent;
  /** The saved version of the instructions ("Version 12"). */
  version: number;
  instructions: { id: string; text: string }[];
  mayDo: { key: string; label: string; level: Level }[];
  /** `value` is text: the board shows "R15" and "5" in the same kind of field. `unit` is the words after it ("" when none). */
  limits: { key: string; label: string; value: string; unit: string }[];
  checks: { key: string; label: string; on: boolean }[];
  /** The "A person looks at 1 in N" switch: on or off. */
  spotCheckOn: boolean;
  /** N in "1 in N". */
  spotCheckEvery: number;
  changes: { date: string; text: string }[];
  /** The model says there are edits not saved, so the bar is up before any edit (the board draws it). The first edit or Undo hands over to the draft. */
  dirty: boolean;
  /** What the server refused, by field (an instruction id or a limit key), in words. Shown under the field until it is edited. Save waits while any is on screen. */
  errors: Record<string, string>;
};

/** One edit, as the screen reports it. */
export type RulesChange =
  | { kind: "instruction"; id: string; text: string }
  | { kind: "add"; text: string }
  | { kind: "level"; key: string; level: Level }
  | { kind: "limit"; key: string; value: string }
  | { kind: "check"; key: string; on: boolean }
  | { kind: "spotCheck"; on: boolean };

/** What a person can edit on the page, and what one Save sends: everything at once. */
export type RulesDraft = Pick<
  RulesVm,
  "instructions" | "mayDo" | "limits" | "checks" | "spotCheckOn"
>;

/** The next id for an instruction that has no saved id yet. */
function nextDraftId(instructions: readonly { id: string }[]): string {
  let highest = 0;
  for (const { id } of instructions) {
    const match = /^new-(\d+)$/.exec(id);
    if (match) highest = Math.max(highest, Number(match[1]));
  }
  return `new-${highest + 1}`;
}

/** A copy of `vm` with one edit applied. Never changes `vm`. An edit that names something not on the page changes nothing. */
export function applyChange<T extends RulesDraft>(
  vm: T,
  change: RulesChange,
): T {
  switch (change.kind) {
    case "instruction":
      return {
        ...vm,
        instructions: vm.instructions.map((item) =>
          item.id === change.id ? { ...item, text: change.text } : item,
        ),
      };
    case "add":
      return {
        ...vm,
        instructions: [
          ...vm.instructions,
          { id: nextDraftId(vm.instructions), text: change.text },
        ],
      };
    case "level":
      return {
        ...vm,
        mayDo: vm.mayDo.map((row) =>
          row.key === change.key ? { ...row, level: change.level } : row,
        ),
      };
    case "limit":
      return {
        ...vm,
        limits: vm.limits.map((row) =>
          row.key === change.key ? { ...row, value: change.value } : row,
        ),
      };
    case "check":
      return {
        ...vm,
        checks: vm.checks.map((row) =>
          row.key === change.key ? { ...row, on: change.on } : row,
        ),
      };
    case "spotCheck":
      return { ...vm, spotCheckOn: change.on };
  }
}

/** A limit is a whole number, with the rand sign in front for money: "5", "R15". */
export const LIMIT_PATTERN = /^R?\d+$/;

/** What is wrong with a draft, by field. */
export function validate(vm: RulesDraft): Record<string, RulesError> {
  const errors: Record<string, RulesError> = {};
  for (const { id, text } of vm.instructions) {
    if (text.trim().length === 0) errors[id] = "empty";
    else if (text.length > INSTRUCTION_MAX) errors[id] = "tooLong";
  }
  for (const { key, value } of vm.limits) {
    if (!LIMIT_PATTERN.test(value.trim())) errors[key] = "numbersOnly";
  }
  return errors;
}
