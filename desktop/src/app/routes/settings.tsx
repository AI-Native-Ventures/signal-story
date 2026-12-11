import { createFileRoute, useRouter } from "@tanstack/react-router";

import { Holding } from "@/ss/screens/Holding";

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
// every build, so it must not open an empty page). Its pages (`/settings/computer`) are siblings, as every other nested
// address in routes.ts is, so this route has no outlet.
function SettingsRouteComponent() {
  const router = useRouter();
  return (
    <Holding
      section="settings"
      onHome={(event) => {
        event.preventDefault();
        router.history.push("/");
      }}
    />
  );
}
