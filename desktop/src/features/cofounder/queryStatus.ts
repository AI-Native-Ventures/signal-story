/**
 * True while a query has not produced its first answer and is actually
 * working on one. A query that is switched off (`enabled: false`) with no data
 * is also `isPending` in TanStack Query, which would keep a screen on its
 * loading line forever; its fetch status is "idle", so it is not loading here.
 */
export function isFirstLoad(query: {
  isPending: boolean;
  fetchStatus: "fetching" | "paused" | "idle";
}): boolean {
  return query.isPending && query.fetchStatus !== "idle";
}
