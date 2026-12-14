import { createFileRoute, useRouter } from "@tanstack/react-router";
import { useCallback } from "react";

import { ssApi } from "@/ss/auth/ssSession";
import { industryName } from "@/ss/leads/industryName";
import { LeadRoute } from "@/ss/leads/LeadsRoutes";

export const Route = createFileRoute("/discovery/leads/$id")({
  component: SsLeadRoute,
});

/** One lead (admin/Lead): fit, history, WhatsApp, contact and source, from the relay. */
function SsLeadRoute() {
  const { id } = Route.useParams();
  const router = useRouter();
  const open = useCallback(
    (path: string) => router.history.push(path),
    [router],
  );
  return (
    <LeadRoute api={ssApi} id={id} onOpen={open} industry={industryName} />
  );
}
