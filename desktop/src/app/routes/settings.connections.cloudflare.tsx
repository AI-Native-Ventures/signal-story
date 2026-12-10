import { createFileRoute } from "@tanstack/react-router";

import { ConnCloudflarePage } from "@/ss/connections/ConnPages";

export const Route = createFileRoute("/settings/connections/cloudflare")({
  component: ConnCloudflarePage,
});
