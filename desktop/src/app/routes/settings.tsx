import { Outlet, createFileRoute, useLocation } from "@tanstack/react-router";

import { SettingsIndex } from "@/ss/shell/SettingsIndex";

import {
  type SettingsSection,
  isSettingsSection,
} from "@/features/settings/ui/SettingsPanels";

type SettingsRouteSearch = {
  section?: SettingsSection;
};

function validateSettingsSearch(
  search: Record<string, unknown>,
): SettingsRouteSearch {
  if (search.section === "doctor") {
    return { section: "agents" };
  }

  return {
    section: isSettingsSection(search.section) ? search.section : undefined,
  };
}

export const Route = createFileRoute("/settings")({
  validateSearch: validateSettingsSearch,
  component: SettingsRouteComponent,
});

// Settings is built in P1-T13. Until then the Settings address draws the holding page (the nav's Settings item is live on
// every build, so it must not open an empty page), and a page below it (`/settings/computer`) draws through the outlet.
function SettingsRouteComponent() {
  const { pathname } = useLocation();
  return <SettingsIndex pathname={pathname} outlet={<Outlet />} />;
}
