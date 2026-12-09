import { useState } from "react";

/**
 * The edit state of a Settings screen: the draft the person is typing, the saved copy Undo goes back to, and whether
 * the unsaved bar shows. The draft is derived from the view model: when the model's content changes (the server sent
 * new numbers) the draft, the saved copy and the bar start again from it. A parent that rebuilds an equal model on
 * every render does not wipe an edit in progress.
 */
export function useSettingsDraft<V extends { unsaved?: boolean }, D>(
  vm: V,
  toDraft: (vm: V) => D,
) {
  const key = JSON.stringify(vm);
  const fresh = () => ({
    key,
    base: toDraft(vm),
    draft: toDraft(vm),
    shown: vm.unsaved === true,
  });
  const [state, setState] = useState(fresh);
  let current = state;
  if (state.key !== key) {
    current = fresh();
    setState(current);
  }
  return {
    draft: current.draft,
    base: current.base,
    /** The unsaved bar is on screen: the model said so, or the person has edited. */
    shown: current.shown,
    /**
     * Replaces the draft. The first edit turns the bar on, unless `quiet` (text still being typed into a field that
     * is not a saved setting).
     */
    edit: (update: (draft: D) => D, quiet = false) =>
      setState((s) => ({
        ...s,
        draft: update(s.draft),
        shown: quiet ? s.shown : true,
      })),
    /** Puts every field back to the saved copy and hides the bar. */
    undo: () => setState((s) => ({ ...s, draft: s.base, shown: false })),
    /** The draft is now the saved copy and the bar goes. */
    commit: () => setState((s) => ({ ...s, base: s.draft, shown: false })),
  };
}
