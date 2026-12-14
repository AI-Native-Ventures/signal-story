import { createFileRoute, useRouter } from "@tanstack/react-router";
import { useCallback } from "react";

import { ssApi } from "@/ss/auth/ssSession";
import { industryName } from "@/ss/leads/industryName";
import { PipelineRoute } from "@/ss/pipeline/PipelineRoute";

export const Route = createFileRoute("/pipeline")({
  component: SsPipelineRoute,
});

/** The Pipeline board (admin/Pipeline): the seven columns from the relay, cards moved by hand. */
function SsPipelineRoute() {
  const router = useRouter();
  const open = useCallback(
    (path: string) => router.history.push(path),
    [router],
  );
  return <PipelineRoute api={ssApi} onOpen={open} industry={industryName} />;
}
