import { createFileRoute } from "@tanstack/react-router";

import { AppConnectionsServices } from "@/ss/connections/AppConnectionsServices";
import { ConnCloudflarePage } from "@/ss/connections/ConnPages";

export const Route = createFileRoute("/settings/connections/cloudflare")({
  component: SettingsCloudflareRoute,
});

function SettingsCloudflareRoute() {
  return (
    <AppConnectionsServices>
      <ConnCloudflarePage />
    </AppConnectionsServices>
  );
}
