import {
  Card,
  ChoicePill,
  NumberField,
  SettingRow,
  Switch,
  WithUnit,
} from "@signal-story/ui";
import { type CSSProperties, type ReactNode, useId, useState } from "react";
import {
  type DraftValue,
  type FormRowSpec,
  type FormSectionSpec,
  type SettingChange,
  type SettingRowSpec,
  type SettingValue,
  changesOf,
  editableRows,
  parseDraft,
  rowError,
  toDraftValue,
} from "./settingsForm.ts";
import { UnsavedBar } from "./UnsavedBar.tsx";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// The settings page made of cards of rows, shared by Entrepreneurs, Commission and billing, and Training and guide. A page
// describes its cards as data (FormSectionSpec) and draws them with `cards`; the unsaved bar is `bar`, for SettingsLayout's
// `after`. Every edit is a draft; Save sends every changed key in ONE call and Undo puts every row back. Library parts only.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const PILLS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const SUMMARY: CSSProperties = {
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};

export type SettingsFormProps = {
  sections: readonly FormSectionSpec[];
  /** The saved values by setting key. A key that is not there yet (owned by a later phase) leaves its row disabled. */
  values: Readonly<Record<string, SettingValue | undefined>>;
  /** The unsaved bar shows on first paint (the boards draw it). It also shows after any edit. */
  unsaved?: boolean;
  /** The person may look and not change (a 403 on the settings): no bar, nothing editable. */
  readOnly?: boolean;
  /** Called with each valid edit as it is made. */
  onChange?: (change: SettingChange) => void;
  /**
   * Called ONCE with every changed key when Save is pressed and no row shows an error. The bar and the edits stay until the
   * promise resolves; a rejection keeps them and the bar says so. A rejection with `status: 403` turns the page read only.
   */
  onSave?: (changes: SettingChange[]) => Promise<void> | void;
  onUndo?: () => void;
};

type Draft = Record<string, DraftValue | undefined>;

/** The edit state of a settings page, and its parts as nodes: the cards, the control of any row, the unsaved bar. */
export function useSettingsForm({
  sections,
  values,
  unsaved,
  readOnly = false,
  onChange,
  onSave,
  onUndo,
}: SettingsFormProps): {
  cards: ReactNode;
  /** The control of one editable row by its setting key, for a page that draws its own rows. `labelId` is the id of its words. */
  controlFor: (key: string, labelId: string) => ReactNode;
  bar: ReactNode;
  /** Everything changed so far, in page order. */
  changes: SettingChange[];
  /** The page is read only (asked for, or refused by the server). */
  locked: boolean;
} {
  const ids = useId();
  const rows = editableRows(sections);
  const [forbidden, setForbidden] = useState(false);
  const locked = readOnly || forbidden;
  const toDraft = (model: { values: typeof values }): Draft =>
    Object.fromEntries(
      rows.map((row) => [row.key, toDraftValue(row, model.values[row.key])]),
    );
  const { draft, base, visible, saving, failure, edit, undo, save } =
    useSettingsDraft({ unsaved, values }, toDraft);
  const changes = changesOf(rows, base, draft);
  const errorOf = (row: SettingRowSpec) => rowError(row, draft[row.key]);
  const blocked = rows.some((row) => errorOf(row) !== undefined);
  const read = (key: string): SettingValue | undefined => {
    const row = rows.find((r) => r.key === key);
    // What is typed now; a row holding something it does not accept reads as nothing, not as its old value.
    return row === undefined || draft[key] === undefined
      ? values[key]
      : parseDraft(row, draft[key]);
  };

  const set = (row: SettingRowSpec, next: DraftValue) => {
    const before = parseDraft(row, draft[row.key]);
    edit((d) => ({ ...d, [row.key]: next }), [row.key]);
    const after = parseDraft(row, next);
    if (after !== undefined && after !== before)
      onChange?.({ key: row.key, value: after });
  };

  const control = (row: SettingRowSpec, labelId: string): ReactNode => {
    const missing = values[row.key] === undefined;
    const current = draft[row.key];
    const error = errorOf(row) ?? failure?.fields[row.key];
    switch (row.kind) {
      case "choice":
        return (
          // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw
          <div role="group" aria-labelledby={labelId} style={PILLS}>
            {row.options.map((option) => (
              <ChoicePill
                key={option.value}
                surface="admin"
                selected={current === option.value}
                disabled={missing || locked}
                onChange={() => set(row, option.value)}
              >
                {option.label}
              </ChoicePill>
            ))}
          </div>
        );
      case "switch":
        return (
          <Switch
            surface="admin"
            labelledBy={labelId}
            checked={current === true}
            disabled={missing}
            readOnly={locked}
            onChange={(checked) => set(row, checked)}
          />
        );
      default:
        return (
          <WithUnit unit={row.unit}>
            <NumberField
              ariaLabel={row.label}
              inputMode="text"
              value={typeof current === "string" ? current : ""}
              error={error}
              disabled={missing}
              readOnly={locked}
              onChange={(text) => set(row, text)}
            />
          </WithUnit>
        );
    }
  };

  const rowNode = (row: FormRowSpec, index: number, section: string) => {
    if (row.kind === "fixed") {
      return (
        <SettingRow key={row.id} label={row.label} note={row.note}>
          {row.value}
        </SettingRow>
      );
    }
    const labelId = `${ids}-${section}-${index}`;
    return (
      <SettingRow
        key={row.key}
        labelId={labelId}
        label={row.label}
        note={typeof row.note === "function" ? row.note(read) : row.note}
      >
        {control(row, labelId)}
      </SettingRow>
    );
  };

  const cards = sections.map((section) => {
    const summary = section.summary?.(read);
    return (
      <Card
        key={section.id}
        title={section.title}
        action={
          summary !== undefined ? (
            <span style={SUMMARY}>{summary}</span>
          ) : undefined
        }
      >
        <div>{section.rows.map((row, i) => rowNode(row, i, section.id))}</div>
      </Card>
    );
  });

  // A server message with no row on this page to sit under still has to be said.
  const shown = new Set(rows.map((row) => row.key));
  const unplaced =
    failure !== undefined &&
    (failure.general ||
      Object.keys(failure.fields).some((key) => !shown.has(key)));

  const bar =
    visible && !locked ? (
      <UnsavedBar
        saveBlocked={blocked}
        saving={saving}
        failed={unplaced}
        onUndo={() => {
          undo();
          onUndo?.();
        }}
        onSave={() => {
          void save(async () => {
            // Nothing changed (the board's bar is up on first paint): saving just puts the bar away.
            if (changes.length === 0) return;
            try {
              await onSave?.(changes);
            } catch (error) {
              if ((error as { status?: number } | null)?.status === 403)
                setForbidden(true);
              throw error;
            }
          });
        }}
      />
    ) : undefined;

  const controlFor = (key: string, labelId: string): ReactNode => {
    const row = rows.find((r) => r.key === key);
    return row === undefined ? null : control(row, labelId);
  };

  return { cards, controlFor, bar, changes, locked };
}
