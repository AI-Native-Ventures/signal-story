import { t } from "@signal-story/i18n";
import type { ReactNode } from "react";
import { formatRand } from "./entrepreneursMoney.ts";

// The model of a settings page made of cards of rows: what a row is, how its stored value is shown and typed back, and which
// rows a draft has changed. Pure, so the rules (whole percent in, basis points out; rand in, cents out; text choices as the
// stored words) are tested without a screen. The page itself is `useSettingsForm` in SettingsForm.tsx.

/** A stored value: text, a whole number (basis points, cents, days, counts) or on/off. */
export type SettingValue = string | number | boolean;

type RowBase = {
  /** The setting key the row sends, for example `commission.step_bps.brought_in`. */
  key: string;
  label: string;
  /** A line under the label, or the words worked out from what is typed now (undefined: no line). */
  note?:
    | string
    | ((read: (key: string) => SettingValue | undefined) => string | undefined);
};

/** Pick one of the stored words. */
export type ChoiceRow = RowBase & {
  kind: "choice";
  options: ReadonlyArray<{ value: string; label: string }>;
};
/** A whole number in a small field, with the words after it. `zeroLabel` is how 0 is written and read ("Last"). */
export type NumberRow = RowBase & {
  kind: "number";
  min: number;
  max: number;
  unit?: string;
  zeroLabel?: string;
};
/** Shown as a whole percent, stored as basis points (10 is sent as 1000). */
export type PercentRow = RowBase & {
  kind: "percent";
  min: number;
  max: number;
  unit?: string;
};
/** Shown as rand ("R500"), stored as whole cents (50000). */
export type MoneyRow = RowBase & { kind: "money"; unit?: string };
export type SwitchRow = RowBase & { kind: "switch" };

export type SettingRowSpec =
  | ChoiceRow
  | NumberRow
  | PercentRow
  | MoneyRow
  | SwitchRow;

/** A line that shows something no one edits here (who makes the calls, what Success is paid): a label and a value. */
export type FixedRowSpec = {
  kind: "fixed";
  id: string;
  label: string;
  note?: string;
  value: ReactNode;
};

export type FormRowSpec = SettingRowSpec | FixedRowSpec;

/** One card: a heading, optionally a figure at its right worked out from the draft, and its rows. */
export type FormSectionSpec = {
  id: string;
  title: string;
  /** The words at the right of the heading ("30% for all three"), from what is typed now. */
  summary?: (read: (key: string) => SettingValue | undefined) => string;
  rows: FormRowSpec[];
};

/** One changed setting, as sent: the key and its stored value. */
export type SettingChange = { key: string; value: SettingValue };

/** What the draft holds for a row: typed text for numbers, percent and money; the stored word for a choice; on/off for a switch. */
export type DraftValue = string | boolean;

const NUMBER = /^\d{1,6}$/;
const PERCENT = /^(\d{1,3})(?:\.(\d{1,2}))?$/;
const MONEY = /^R?(\d{1,3}(?:,\d{3})+|\d{1,9})(?:\.(\d{1,2}))?$/i;

/** How a stored value reads in its field. Undefined when the setting is not there. */
export function toDraftValue(
  row: SettingRowSpec,
  stored: SettingValue | undefined,
): DraftValue | undefined {
  if (stored === undefined) return undefined;
  switch (row.kind) {
    case "choice":
      return String(stored);
    case "switch":
      return stored === true;
    case "percent":
      return typeof stored === "number" ? String(stored / 100) : undefined;
    case "money":
      return typeof stored === "number" ? formatRand(stored) : undefined;
    case "number":
      return typeof stored === "number"
        ? stored === 0 && row.zeroLabel !== undefined
          ? row.zeroLabel
          : String(stored)
        : undefined;
  }
}

/** The stored value a typed draft means, or undefined when it is not a value the row accepts. */
export function parseDraft(
  row: SettingRowSpec,
  draft: DraftValue | undefined,
): SettingValue | undefined {
  if (draft === undefined) return undefined;
  switch (row.kind) {
    case "choice":
      return typeof draft === "string" &&
        row.options.some((o) => o.value === draft)
        ? draft
        : undefined;
    case "switch":
      return typeof draft === "boolean" ? draft : undefined;
    case "number": {
      if (typeof draft !== "string") return undefined;
      const text = draft.trim();
      if (
        row.zeroLabel !== undefined &&
        text.toLowerCase() === row.zeroLabel.toLowerCase()
      )
        return row.min <= 0 ? 0 : undefined;
      if (!NUMBER.test(text)) return undefined;
      const n = Number(text);
      return n >= row.min && n <= row.max ? n : undefined;
    }
    case "percent": {
      if (typeof draft !== "string") return undefined;
      const text = draft.trim().replace(/%$/, "").trim();
      const m = PERCENT.exec(text);
      if (!m) return undefined;
      const whole = Number(m[1]);
      const bps = whole * 100 + Number((m[2] ?? "").padEnd(2, "0"));
      return bps >= row.min * 100 && bps <= row.max * 100 ? bps : undefined;
    }
    case "money": {
      if (typeof draft !== "string") return undefined;
      const m = MONEY.exec(draft.trim().replace(/\s/g, ""));
      if (!m) return undefined;
      const rand = Number((m[1] ?? "").replaceAll(",", ""));
      const cents = Number((m[2] ?? "").padEnd(2, "0"));
      return rand * 100 + cents;
    }
  }
}

/** The words under a field that does not hold a value its row accepts. Undefined when it does. */
export function rowError(
  row: SettingRowSpec,
  draft: DraftValue | undefined,
): string | undefined {
  if (draft === undefined) return undefined;
  if (parseDraft(row, draft) !== undefined) return undefined;
  switch (row.kind) {
    case "number":
      return row.zeroLabel !== undefined
        ? t("settingsForm.errors.rangeOrWord", {
            min: row.min,
            max: row.max,
            word: row.zeroLabel,
          })
        : t("settingsForm.errors.range", { min: row.min, max: row.max });
    case "percent":
      return t("settingsForm.errors.range", { min: row.min, max: row.max });
    case "money":
      return t("settingsForm.errors.money");
    default:
      return undefined;
  }
}

/** Every editable row of the sections, in the order the page draws them. */
export function editableRows(
  sections: readonly FormSectionSpec[],
): SettingRowSpec[] {
  return sections.flatMap((section) =>
    section.rows.filter((row): row is SettingRowSpec => row.kind !== "fixed"),
  );
}

/**
 * The settings a draft has changed since the saved draft, in page order, each as its stored value. A row whose draft does not
 * hold a value (an error) or whose setting is missing is left out: it is never sent.
 */
export function changesOf(
  rows: readonly SettingRowSpec[],
  saved: Readonly<Record<string, DraftValue | undefined>>,
  draft: Readonly<Record<string, DraftValue | undefined>>,
): SettingChange[] {
  const changes: SettingChange[] = [];
  for (const row of rows) {
    const before = parseDraft(row, saved[row.key]);
    if (before === undefined) continue;
    const now = parseDraft(row, draft[row.key]);
    if (now !== undefined && now !== before)
      changes.push({ key: row.key, value: now });
  }
  return changes;
}
