import { t } from "@signal-story/i18n";
import { useCallback, useEffect, useRef, useState } from "react";
import { type SsApi, SsApiError } from "../api/client.ts";
import type {
  PipelineBoardJson,
  PipelineStageName,
} from "../api/pipelineTypes.ts";
import { MoveRefused } from "../screens/Pipeline.vm.ts";
import { refusalWords, stageOfCard } from "./toVm.ts";

// The state behind the Pipeline page: the board from the relay, kept fresh, and the one way a card moves. No screen code
// here. A newer answer always wins over an older one still in flight, and an answer that says nothing new keeps the
// board object it already had, so the board on screen is not rebuilt (and no notice cleared) for nothing.

/** The part of the typed client the page uses, so a test can hand in a fake. */
export type PipelineApi = Pick<SsApi, "pipeline" | "moveCard">;

/** How often the board is read again while the page is open, and also whenever the window gets focus. */
export const PIPELINE_REFRESH_MS = 30_000;

export type PipelineLoaded =
  | { state: "loading" }
  | { state: "failed" }
  | { state: "forbidden" }
  | { state: "ready"; board: PipelineBoardJson };

export type PipelineHandle = {
  loaded: PipelineLoaded;
  /** Read the board again now (a failed first load starts over from "loading"). */
  reload: () => void;
  /**
   * Move a card. Resolves when the relay accepted it; rejects with `MoveRefused` (words a person can read) when the relay
   * refused it, or another error when it could not say. A card someone else moved first is read again and the board
   * shows it where it is now.
   */
  move: (businessId: string, to: PipelineStageName) => Promise<void>;
};

export function usePipeline(
  api: PipelineApi,
  options: { refreshMs?: number } = {},
): PipelineHandle {
  const refreshMs = options.refreshMs ?? PIPELINE_REFRESH_MS;
  const [loaded, setLoaded] = useState<PipelineLoaded>({ state: "loading" });
  const board = useRef<PipelineBoardJson | null>(null);
  const newest = useRef(0);
  // The stage each card is expected to be in at the relay: what the board showed, then where this page last sent it.
  const expected = useRef(new Map<string, PipelineStageName>());
  // Cards whose move the relay has not answered yet. A board read landing in between must not forget where the
  // in-flight move put the card: a second drag is sent from there, not from the (stale) board.
  const inFlight = useRef(new Set<string>());

  const read = useCallback(
    async (initial: boolean) => {
      const mine = ++newest.current;
      try {
        const answer = await api.pipeline();
        if (mine !== newest.current) return;
        // Forget expected stages the board now decides, but keep the cards with a move still in flight.
        for (const id of [...expected.current.keys()]) {
          if (!inFlight.current.has(id)) expected.current.delete(id);
        }
        const same =
          board.current !== null &&
          JSON.stringify(board.current) === JSON.stringify(answer);
        if (!same) board.current = answer;
        // Same board: keep the object, and the page does not change.
        setLoaded((was) =>
          same && was.state === "ready"
            ? was
            : { state: "ready", board: board.current as PipelineBoardJson },
        );
      } catch (error) {
        if (mine !== newest.current) return;
        const forbidden = error instanceof SsApiError && error.status === 403;
        // A background read that fails leaves the board that is on screen; only the first read has nothing to keep.
        if (initial || forbidden)
          setLoaded({ state: forbidden ? "forbidden" : "failed" });
      }
    },
    [api],
  );

  useEffect(() => {
    void read(true);
    const timer = setInterval(() => void read(false), refreshMs);
    const onFocus = () => void read(false);
    window.addEventListener("focus", onFocus);
    return () => {
      newest.current += 1;
      clearInterval(timer);
      window.removeEventListener("focus", onFocus);
    };
  }, [read, refreshMs]);

  const reload = useCallback(() => {
    setLoaded((was) => (was.state === "ready" ? was : { state: "loading" }));
    void read(true);
  }, [read]);

  const move = useCallback(
    async (businessId: string, to: PipelineStageName) => {
      const from =
        expected.current.get(businessId) ??
        (board.current ? stageOfCard(board.current, businessId) : undefined);
      if (!from) throw new Error("the card is not on the board");
      expected.current.set(businessId, to);
      inFlight.current.add(businessId);
      try {
        await api.moveCard({ businessId, to, expectedFrom: from });
      } catch (error) {
        expected.current.delete(businessId);
        if (error instanceof SsApiError) {
          if (error.code === "stage_changed") {
            // Someone moved it first: the board shows where it is now.
            void read(false);
          }
          // The relay's own sentence when it sent one: the page's copy is only the fallback for an answer with none.
          const words =
            error.status === 403
              ? t("admin.pipeline-wire.refused.forbidden")
              : error.message && error.message !== error.code
                ? error.message
                : refusalWords(error.code);
          if (words) throw new MoveRefused(words);
        }
        throw error;
      } finally {
        inFlight.current.delete(businessId);
      }
      // The counts and the columns changed: read the board again.
      void read(false);
    },
    [api, read],
  );

  return { loaded, reload, move };
}
