import { createRootRoute } from "@tanstack/react-router";

import { AppShell } from "@/app/AppShell";

function RootRoute() {
  return <AppShell />;
}

export const Route = createRootRoute({
  component: RootRoute,
});
