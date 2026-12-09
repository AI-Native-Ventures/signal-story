import { useState } from "react";
import { type SettingsFieldErrors, fieldErrorsOf } from "./settingsSave.ts";

/** What the last Save was refused with: messages by field, and whether the bar must say so itself. */
export type SaveFailure = { fields: SettingsFieldErrors; general: boolean };

/**
 * The edit state of a Settings screen: the draft the person is typing, the saved copy Undo goes back to, whether a Save
 * is in flight and what the last Save was refused with.
 *
 * `toDraft` must read only the saved settings (what the person can edit and what the checks need), never live figures:
 * the draft starts again from the view model only when those values change. A counter moving under the page (messages
 * sent today, the nav count), or a parent rebuilding an equal model, leaves an edit in progress alone.
 *
 * `comparable` drops parts of the draft that are not saved settings (a half-typed word), so they do not count as a change.
 */
export function useSettingsDraft<V extends { unsaved?: boolean }, D>(
  vm: V,
  toDraft: (vm: V) => D,
  comparable: (draft: D) => unknown = (draft) => draft,
) {
  const key = JSON.stringify(toDraft(vm));
  const fresh = () => ({
    key,
    base: toDraft(vm),
    draft: toDraft(vm),
    /** The model says the bar is up before any edit (the board draws it). The first edit hands over to `dirty`. */
    forced: vm.unsaved === true,
    saving: false,
    failure: undefined as SaveFailure | undefined,
  });
  const [state, setState] = useState(fresh);
  let current = state;
  if (state.key !== key) {
    current = fresh();
    setState(current);
  }
  const dirty =
    JSON.stringify(comparable(current.draft)) !==
    JSON.stringify(comparable(current.base));
  return {
    draft: current.draft,
    base: current.base,
    dirty,
    /** The unsaved bar is on screen: the model forced it, or the draft differs from the saved copy. */
    visible: current.forced || dirty,
    saving: current.saving,
    failure: current.failure,
    /**
     * Replaces the draft. `clears` are the setting keys this edit answers, so their server messages go.
     * Any edit takes the bar's own "not saved" line away.
     */
    edit: (update: (draft: D) => D, clears: readonly string[] = []) =>
      setState((s) => {
        const fields = Object.fromEntries(
          Object.entries(s.failure?.fields ?? {}).filter(
            ([k]) => !clears.includes(k),
          ),
        );
        return {
          ...s,
          draft: update(s.draft),
          forced: false,
          failure: Object.keys(fields).length
            ? { fields, general: false }
            : undefined,
        };
      }),
    /** Puts every field back to the saved copy and hides the bar. */
    undo: () =>
      setState((s) => ({
        ...s,
        draft: s.base,
        forced: false,
        failure: undefined,
      })),
    /**
     * Sends the draft as it is now. On success it becomes the saved copy. On rejection the draft and the bar stay and
     * the server's messages are kept by field. A second click while one is in flight does nothing.
     */
    save: async (send: () => Promise<void> | void) => {
      if (current.saving) return;
      const sent = current.draft;
      const startedFor = current.key;
      setState((s) => ({ ...s, saving: true, failure: undefined }));
      try {
        await send();
        setState((s) =>
          s.key !== startedFor
            ? { ...s, saving: false }
            : { ...s, base: sent, forced: false, saving: false },
        );
      } catch (error) {
        const fields = fieldErrorsOf(error);
        setState((s) => ({
          ...s,
          saving: false,
          failure: { fields, general: Object.keys(fields).length === 0 },
        }));
      }
    },
  };
}
