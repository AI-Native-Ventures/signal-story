import { useCallback, useEffect, useRef, useState } from "react";
import { SsApiError, type SsApi } from "../api/client.ts";
import type {
  LeadCounts,
  LeadDetailJson,
  LeadRowJson,
  LeadTab,
} from "../api/pipelineTypes.ts";
import { LEADS_PAGE_SIZE } from "./toVm.ts";

// The state behind the three leads pages. No screen code here: each hook loads from the typed API and says what the page
// is doing (loading, failed, forbidden, not found, ready). A newer request always wins over an older one still in flight.

/** The part of the typed client these pages use, so a test can hand in a fake. */
export type LeadsApi = Pick<SsApi, "leads" | "lead" | "addLead" | "markLost">;

export type Failure = "failed" | "forbidden" | "notFound";

export function failureOf(error: unknown): Failure {
  if (error instanceof SsApiError) {
    if (error.status === 403) return "forbidden";
    if (error.status === 404) return "notFound";
  }
  return "failed";
}

export type LeadsPage = {
  rows: LeadRowJson[];
  /** The counts of the first page of the tab, kept while the admin pages on (a later page answers none). */
  counts: LeadCounts;
  hasPrevious: boolean;
  hasNext: boolean;
  /** Rows before this page. */
  offset: number;
};

export type LeadsLoaded =
  | { state: "loading" }
  | { state: Failure }
  | { state: "ready"; page: LeadsPage };

export type LeadsList = {
  loaded: LeadsLoaded;
  stage: LeadTab;
  setStage: (stage: LeadTab) => void;
  next: () => void;
  previous: () => void;
  reload: () => void;
};

/**
 * The Leads list: one page of eight at a time, by cursor. The cursors of the pages already seen are kept in a stack, so
 * Previous is a pop and Next a push; the counts come with the first page and are kept while paging on. Changing the tab
 * goes back to its first page.
 */
export function useLeadsList(api: LeadsApi): LeadsList {
  const [stage, setStageState] = useState<LeadTab>("all");
  // `cursors[n]` is the cursor that fetches page n + 1 (page 0 has none).
  const [cursors, setCursors] = useState<string[]>([]);
  const [attempt, setAttempt] = useState(0);
  const [loaded, setLoaded] = useState<LeadsLoaded>({ state: "loading" });
  const counts = useRef<LeadCounts | null>(null);
  const nextCursor = useRef<string | null>(null);

  const cursor = cursors.length > 0 ? cursors[cursors.length - 1] : undefined;
  const depth = cursors.length;

  useEffect(() => {
    void attempt;
    let current = true;
    api.leads({ stage, cursor, limit: LEADS_PAGE_SIZE }).then(
      (answer) => {
        if (!current) return;
        if (answer.counts) counts.current = answer.counts;
        nextCursor.current = answer.next;
        if (!counts.current) {
          setLoaded({ state: "failed" });
          return;
        }
        setLoaded({
          state: "ready",
          page: {
            rows: answer.rows,
            counts: counts.current,
            hasPrevious: depth > 0,
            hasNext: answer.next !== null,
            offset: depth * LEADS_PAGE_SIZE,
          },
        });
      },
      (error: unknown) => {
        if (current) setLoaded({ state: failureOf(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [api, stage, cursor, depth, attempt]);

  const setStage = useCallback((next: LeadTab) => {
    setStageState(next);
    setCursors([]);
    counts.current = null;
    setLoaded({ state: "loading" });
  }, []);
  const next = useCallback(() => {
    const ahead = nextCursor.current;
    if (ahead === null) return;
    // A second press before the page arrives has no further cursor to push.
    nextCursor.current = null;
    setCursors((stack) => [...stack, ahead]);
  }, []);
  const previous = useCallback(() => {
    setCursors((stack) => stack.slice(0, -1));
  }, []);
  const reload = useCallback(() => {
    // After a change somewhere else the counts and the first page are stale: start over.
    counts.current = null;
    setCursors([]);
    setLoaded({ state: "loading" });
    setAttempt((n) => n + 1);
  }, []);
  return { loaded, stage, setStage, next, previous, reload };
}

export type LeadLoaded =
  | { state: "loading" }
  | { state: Failure }
  | { state: "ready"; lead: LeadDetailJson };

/** One lead, loaded again on `reload` (after it was marked lost, say). */
export function useLead(
  api: Pick<LeadsApi, "lead">,
  id: string,
): { loaded: LeadLoaded; reload: () => void } {
  const [loaded, setLoaded] = useState<LeadLoaded>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    void attempt;
    let current = true;
    api.lead(id).then(
      (lead) => {
        if (current) setLoaded({ state: "ready", lead });
      },
      (error: unknown) => {
        if (current) setLoaded({ state: failureOf(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [api, id, attempt]);
  return {
    loaded,
    // A reload keeps the page up while the lead is fetched again: no flash of the spinner.
    reload: useCallback(() => setAttempt((n) => n + 1), []),
  };
}
