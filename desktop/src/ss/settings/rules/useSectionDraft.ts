import { useState } from "react";
import {
  type SettingsFieldErrors,
  fieldErrorsOf,
} from "../../screens/settingsSave.ts";

/**
 * The draft after the model's saved values changed: each field takes the model's value unless the person has edited it
 * since the saved copy it was started from (it differs from `oldBase`). A field typed into while a save is pending
 * therefore keeps what was typed, and stays changed against the new saved copy.
 */
function rebase<D extends Record<string, unknown>>(
  oldBase: D,
  draft: D,
  saved: D,
): D {
  const next = { ...saved };
  for (const field of Object.keys(saved) as (keyof D)[]) {
    if (draft[field] !== oldBase[field]) next[field] = draft[field];
  }
  return next;
}

/** The edit state of one section: the draft being typed, the saved copy Undo returns to, and the server's field messages. */
export function useSectionDraft<D extends Record<string, unknown>>(saved: D) {
  const key = JSON.stringify(saved);
  const [state, setState] = useState(() => ({
    key,
    base: saved,
    draft: saved,
    server: {} as SettingsFieldErrors,
  }));
  let current = state;
  // The saved values changed under the screen (a save went through, or another person changed them): the saved copy is
  // the model's, and the draft follows it except for fields the person has edited. An equal model changes nothing.
  if (state.key !== key) {
    current = {
      key,
      base: saved,
      draft: rebase(state.base, state.draft, saved),
      server: state.server,
    };
    setState(current);
  }
  const dirty = JSON.stringify(current.draft) !== JSON.stringify(current.base);
  return {
    draft: current.draft,
    base: current.base,
    dirty,
    /** Server messages by field name, until the person edits that field. */
    server: current.server,
    /** Replaces the draft. `clears` are the fields this edit answers. */
    edit: (update: (draft: D) => D, clears: readonly string[] = []) =>
      setState((s) => ({
        ...s,
        draft: update(s.draft),
        server: Object.fromEntries(
          Object.entries(s.server).filter(([k]) => !clears.includes(k)),
        ),
      })),
    undo: () => setState((s) => ({ ...s, draft: s.base, server: {} })),
    /** The sent draft is now the saved copy. */
    saved: (sent: D) => setState((s) => ({ ...s, base: sent, server: {} })),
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
