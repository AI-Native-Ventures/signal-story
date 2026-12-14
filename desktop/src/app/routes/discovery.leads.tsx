import { createFileRoute, useRouter } from "@tanstack/react-router";
import { useCallback } from "react";

import { ssApi } from "@/ss/auth/ssSession";
import { industryName } from "@/ss/leads/industryName";
import { LeadsListRoute } from "@/ss/leads/LeadsRoutes";

export const Route = createFileRoute("/discovery/leads")({
  component: SsLeadsRoute,
});

/** Lead discovery, Leads tab: the list from the relay (admin/LeadsList). */
function SsLeadsRoute() {
  const router = useRouter();
  const open = useCallback(
    (path: string) => router.history.push(path),
    [router],
  );
  return <LeadsListRoute api={ssApi} onOpen={open} industry={industryName} />;
}
