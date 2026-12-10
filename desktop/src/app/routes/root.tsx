import { Outlet, createRootRoute, useLocation } from "@tanstack/react-router";

import { AppShell } from "@/app/AppShell";
import { UserStatusLookupProvider } from "@/features/user-status/UserStatusLookupContext";

/** The Signal Story pages that stand alone: no Colony shell (sidebar, top bar, overlays) around them. */
const STANDALONE_PATHS = new Set(["/signin", "/first-run"]);

function RootRoute() {
  const { pathname } = useLocation();
  if (STANDALONE_PATHS.has(pathname)) return <Outlet />;
  return (
    <UserStatusLookupProvider>
      <AppShell />
    </UserStatusLookupProvider>
  );
}

export const Route = createRootRoute({
  component: RootRoute,
});
