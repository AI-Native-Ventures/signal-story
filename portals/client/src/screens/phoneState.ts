import { useState } from "react";

/**
 * A pick-one choice that follows the view model. It starts at what the view model says and shows what the owner picks
 * after that, but a new value from the view model (the server changed the plan, a retry reset it) wins over an older
 * pick, so the screen never shows a choice the data no longer holds. The older pick is dropped for good when the view
 * model moves: if the value later comes back, it is the view model's again, not the pick's.
 *
 * Rejection with an unchanged value: the reset triggers only when the view model's value moves, so if the app rejects
 * a pick and sends a view model whose pick field is the same as before, the pick stands. A screen drawn purely from
 * the view model (Notices) reverts on its own; a useChoice screen reverts only when the parent remounts it (a key
 * change), which is how the app must force a revert in that case.
 */
export function useChoice<T extends string>(fromVm: T): [T, (next: T) => void] {
  const [state, setState] = useState<{ base: T; value: T }>({
    base: fromVm,
    value: fromVm,
  });
  if (state.base !== fromVm) {
    // The view model moved: forget the pick (React re-renders at once, before anything is drawn).
    setState({ base: fromVm, value: fromVm });
    return [fromVm, (next) => setState({ base: fromVm, value: next })];
  }
  return [state.value, (next) => setState({ base: fromVm, value: next })];
}
