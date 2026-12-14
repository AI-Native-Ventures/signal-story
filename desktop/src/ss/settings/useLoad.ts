import { useCallback, useEffect, useRef, useState } from "react";

export type Loaded<T> =
  | { state: "loading" }
  | { state: "failed"; error: unknown }
  | { state: "ready"; data: T };

/**
 * Runs `load` when the page opens and again when `key` changes, and on `reload()`. Only the newest call's answer is kept,
 * so a slow earlier answer never replaces a later one (a filter changed while a page was coming).
 */
export function useLoad<T>(load: () => Promise<T>, key: string) {
  const [value, setValue] = useState<Loaded<T>>({ state: "loading" });
  const newest = useRef(0);
  const loadRef = useRef(load);
  loadRef.current = load;
  const run = useCallback(async (keep: boolean) => {
    const mine = ++newest.current;
    if (!keep) setValue({ state: "loading" });
    try {
      const data = await loadRef.current();
      if (mine === newest.current) setValue({ state: "ready", data });
    } catch (error) {
      if (mine === newest.current) setValue({ state: "failed", error });
    }
  }, []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` is the reason to load again
  useEffect(() => {
    void run(false);
  }, [key, run]);
  return { value, reload: () => run(true) };
}
