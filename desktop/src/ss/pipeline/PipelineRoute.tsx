import { t } from "@signal-story/i18n";
import { useMemo } from "react";
import { PipelineScreen } from "../screens/Pipeline.tsx";
import type { PipelineStage } from "../screens/Pipeline.vm.ts";
import { WireState } from "../shell/WireState.tsx";
import { type IndustryName, pipelineVm } from "./toVm.ts";
import { type PipelineApi, usePipeline } from "./usePipeline.ts";

const noIndustry: IndustryName = () => undefined;

export type PipelineRouteProps = {
  api: PipelineApi;
  /** Open an address (the router glue). */
  onOpen: (path: string) => void;
  industry?: IndustryName;
  /** The clock, for the "moved 3 days ago" notes; a test hands in its own. */
  now?: () => Date;
  /** Read the board again this often, in ms (30 seconds in the app). */
  refreshMs?: number;
};

/** The Pipeline page: the board from the relay, moves by hand, read again every 30 seconds and when the window is focused. */
export function PipelineRoute({
  api,
  onOpen,
  industry = noIndustry,
  now = () => new Date(),
  refreshMs,
}: PipelineRouteProps) {
  const { loaded, reload, move } = usePipeline(api, { refreshMs });
  const board = loaded.state === "ready" ? loaded.board : null;
  // One view model per board: the screen's board keeps what a person has dragged until a different board arrives.
  // The clock day is in the key so the "moved N days ago" words re-derive on the next render after midnight; a read
  // that returns the same board keeps the board object, so the words refresh with the next changed board or render.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `now` and `industry` are a clock and a lookup, not data.
  const dayKey = now().toDateString();
  const vm = useMemo(
    () => (board ? pipelineVm(board, now(), industry) : null),
    [board, dayKey],
  );
  if (!vm) {
    return (
      <WireState
        state={loaded.state === "ready" ? "loading" : loaded.state}
        active="pipeline"
        words={{
          title: t("admin.pipeline-wire.title"),
          loading: t("admin.pipeline-wire.state.loading"),
          failed: t("admin.pipeline-wire.state.failed"),
          forbidden: t("admin.pipeline-wire.state.forbidden"),
          notFound: t("admin.pipeline-wire.state.notFound"),
          retry: t("admin.pipeline-wire.state.retry"),
        }}
        onRetry={reload}
      />
    );
  }
  return (
    <PipelineScreen
      vm={vm}
      onMove={(id: string, to: PipelineStage) => move(id, to)}
      onOpenCard={(id) => onOpen(`/discovery/leads/${encodeURIComponent(id)}`)}
    />
  );
}
