import { createFileRoute } from "@tanstack/react-router";

import { AppConnectionsServices } from "@/ss/connections/AppConnectionsServices";
import { ConnGitHubPage } from "@/ss/connections/ConnPages";

export const Route = createFileRoute("/settings/connections/github")({
  component: SettingsGitHubRoute,
});

function SettingsGitHubRoute() {
  return (
    <AppConnectionsServices>
      <ConnGitHubPage />
    </AppConnectionsServices>
  );
}
