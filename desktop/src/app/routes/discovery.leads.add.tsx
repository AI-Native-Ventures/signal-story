import { createFileRoute, useRouter } from "@tanstack/react-router";
import { useCallback } from "react";

import { ssApi } from "@/ss/auth/ssSession";
import { AddLeadRoute } from "@/ss/leads/LeadsRoutes";

export const Route = createFileRoute("/discovery/leads/add")({
  component: SsAddLeadRoute,
});

/** Add lead (admin/AddLead): adds a business by hand, or points to the record that already has it. */
function SsAddLeadRoute() {
  const router = useRouter();
  const open = useCallback(
    (path: string) => router.history.push(path),
    [router],
  );
  return <AddLeadRoute api={ssApi} onOpen={open} />;
}
