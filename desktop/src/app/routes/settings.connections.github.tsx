import { createFileRoute } from "@tanstack/react-router";

import { ConnGitHubPage } from "@/ss/connections/ConnPages";

export const Route = createFileRoute("/settings/connections/github")({
  component: ConnGitHubPage,
});
