import { useState } from "react";
import {
  type SettingsFieldErrors,
  fieldErrorsOf,
} from "../../screens/settingsSave.ts";

/** Edit counts by field: how many times the person has changed it. Only ever goes up. */
type Generations = Record<string, number>;

const generation = (gens: Generations, field: string) => gens[field] ?? 0;

/**
 * The draft after the model's saved values changed. A field takes the model's value only when the person has not edited
 * it since the last save that covered it (its edit generation is not newer than the settled one). A field typed into
 * while a save is pending keeps what was typed, even when it was typed back to the value it had before the save.
 */
function rebase<D extends Record<string, unknown>>(
  draft: D,
  saved: D,
  edits: Generations,
  settled: Generations,
): D {
  const next = { ...saved };
  for (const field of Object.keys(saved) as (keyof D & string)[]) {
    if (generation(edits, field) > generation(settled, field))
      next[field] = draft[field];
  }
  return next;
}

/**
 * The edit state of one section: the draft being typed, the saved copy Undo returns to, and the server's field messages.
 *
 * Every change to a field bumps that field's edit generation. A save settles only the generations it was sent with, so a
 * keystroke made while it is pending is still an unsaved edit afterwards, and the model catching up (an echo of what was
 * saved) never overwrites it.
 */
export function useSectionDraft<D extends Record<string, unknown>>(saved: D) {
  const key = JSON.stringify(saved);
  const [state, setState] = useState(() => ({
    key,
    base: saved,
    draft: saved,
    server: {} as SettingsFieldErrors,
    edits: {} as Generations,
    settled: {} as Generations,
  }));
  let current = state;
  // The saved values changed under the screen (a save went through, or another person changed them): the saved copy is
  // the model's, and the draft follows it except for fields with an edit no save has covered. An equal model changes nothing.
  if (state.key !== key) {
    current = {
      ...state,
      key,
      base: saved,
      draft: rebase(state.draft, saved, state.edits, state.settled),
    };
    setState(current);
  }
  const dirty = JSON.stringify(current.draft) !== JSON.stringify(current.base);
  const sentEdits = current.edits;
  return {
    draft: current.draft,
    base: current.base,
    dirty,
    /** Server messages by field name, until the person edits that field. */
    server: current.server,
    /**
     * Whether the person has edited this field since the last save that settled it. A refused save settles nothing, so
     * an edited field stays unsettled until a later save goes through.
     */
    unsettled: (field: string) =>
      generation(current.edits, field) > generation(current.settled, field),
    /** Replaces the draft. `clears` are the fields this edit answers. */
    edit: (update: (draft: D) => D, clears: readonly string[] = []) =>
      setState((s) => {
        const draft = update(s.draft);
        const edits = { ...s.edits };
        for (const field of Object.keys(draft)) {
          if (draft[field] !== s.draft[field])
            edits[field] = generation(edits, field) + 1;
        }
        return {
          ...s,
          draft,
          edits,
          server: Object.fromEntries(
            Object.entries(s.server).filter(([k]) => !clears.includes(k)),
          ),
        };
      }),
    /** Puts every field back to the saved copy: nothing is edited any more. */
    undo: () =>
      setState((s) => ({
        ...s,
        draft: s.base,
        server: {},
        settled: { ...s.edits },
      })),
    /**
     * The sent draft is now the saved copy. Only the edits that existed when this render's Save was clicked are settled:
     * a field changed since then stays an unsaved edit.
     */
    saved: (sent: D) =>
      setState((s) => {
        const settled = { ...s.settled };
        for (const field of Object.keys(sentEdits)) {
          settled[field] = Math.max(
            generation(settled, field),
            generation(sentEdits, field),
          );
        }
        return { ...s, base: sent, server: {}, settled };
      }),
    /** Keeps what the server said about each field. */
    refused: (error: unknown) =>
      setState((s) => ({ ...s, server: fieldErrorsOf(error) })),
  };
}

/** Thrown by a section's `save` when a field still shows an error: nothing is sent. */
export class SectionInvalid extends Error {
  constructor() {
    super("A field has an error");
    this.name = "SectionInvalid";
  }
}
