import { createFileRoute } from "@tanstack/react-router";

import { AppSettingsServices } from "@/ss/settings/AppSettingsServices";
import { ProfilePage } from "@/ss/settings/ProfilePage";

export const Route = createFileRoute("/settings/profile")({
  component: SettingsProfileRoute,
});

/** Settings, My profile. */
function SettingsProfileRoute() {
  return (
    <AppSettingsServices>
      <ProfilePage />
    </AppSettingsServices>
  );
}
