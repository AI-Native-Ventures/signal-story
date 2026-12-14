import { createFileRoute } from "@tanstack/react-router";

import { AppSettingsServices } from "@/ss/settings/AppSettingsServices";
import { ProfilePage } from "@/ss/settings/ProfilePage";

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

// Settings opens on My profile: every admin has one, whatever their role, and People and access is a click away for those who
// may use it. Its other pages (`/settings/people`, `/settings/profile`, ...) are siblings, as every other nested address in
// routes.ts is, so this route has no outlet.
function SettingsRouteComponent() {
  return (
    <AppSettingsServices>
      <ProfilePage />
    </AppSettingsServices>
  );
}
