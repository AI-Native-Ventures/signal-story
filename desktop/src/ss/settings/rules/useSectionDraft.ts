import { useState } from "react";
import {
  type SettingsFieldErrors,
  fieldErrorsOf,
} from "../../screens/settingsSave.ts";

/** The edit state of one section: the draft being typed, the saved copy Undo returns to, and the server's field messages. */
export function useSectionDraft<D>(saved: D) {
  const key = JSON.stringify(saved);
  const fresh = () => ({
    key,
    base: saved,
    draft: saved,
    server: {} as SettingsFieldErrors,
  });
  const [state, setState] = useState(fresh);
  let current = state;
  // The saved values changed under the screen: start again from them. An equal model leaves an edit alone.
  if (state.key !== key) {
    current = fresh();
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
