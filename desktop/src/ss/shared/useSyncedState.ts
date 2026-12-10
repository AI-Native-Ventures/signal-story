import { useState } from "react";

/**
 * State a person can change, that starts from a view model value and follows it: when `value` changes (by `same`,
 * default `Object.is`) the state is replaced by the new value. The same value in a new object leaves the person's
 * edit alone, so a parent that rebuilds its view model on every render does not clobber typing.
 */
export function useSyncedState<T>(
  value: T,
  same: (a: T, b: T) => boolean = Object.is,
) {
  const [state, setState] = useState(value);
  const [seen, setSeen] = useState(value);
  if (!same(seen, value)) {
    setSeen(value);
    setState(value);
  }
  return [state, setState] as const;
}
