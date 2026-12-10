import { useState } from "react";
import {
  type SettingsFieldErrors,
  fieldErrorsOf,
  isForbiddenError,
} from "./settingsSave.ts";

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
 *
 * `forbidden` is true after a Save the server refused with a 403 (the person's role may not make the change). The draft and
 * the bar stay; the screen draws its "not allowed" banner. Any edit, Undo or the next Save takes it away.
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
    forbidden: false,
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
  /**
   * Sends the draft as it is now. On success it becomes the saved copy. On rejection the draft and the bar stay and
   * the server's messages are kept by field. A second click while one is in flight does nothing.
   */
  const save = async (send: () => Promise<void> | void) => {
    if (current.saving) return;
    const sent = current.draft;
    const startedFor = current.key;
    setState((s) => ({
      ...s,
      saving: true,
      failure: undefined,
      forbidden: false,
    }));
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
        forbidden: isForbiddenError(error),
        failure: { fields, general: Object.keys(fields).length === 0 },
      }));
    }
  };
  return {
    draft: current.draft,
    base: current.base,
    dirty,
    /** The unsaved bar is on screen: the model forced it, or the draft differs from the saved copy. */
    visible: current.forced || dirty,
    saving: current.saving,
    failure: current.failure,
    forbidden: current.forbidden,
    /**
     * True when the last Save was refused and no field on this screen says why, so the bar must: the server named no field,
     * or a field the screen does not show (`shownKeys`). A 403 is not this: it has its own banner.
     */
    unplaced: (shownKeys: ReadonlySet<string>) =>
      current.failure !== undefined &&
      !current.forbidden &&
      (current.failure.general ||
        Object.keys(current.failure.fields).some((k) => !shownKeys.has(k))),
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
          forbidden: false,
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
        forbidden: false,
        failure: undefined,
      })),
    save,
    /**
     * `save` for a patch: with nothing changed it sends nothing (the bar still goes, as a Save of an unchanged form does);
     * otherwise `send` gets the patch once.
     */
    saveChanges: <P extends object>(
      patch: P,
      send: ((patch: P) => Promise<void> | void) | undefined,
    ) =>
      save(async () => {
        if (Object.keys(patch).length === 0) return;
        await send?.(patch);
      }),
  };
}
