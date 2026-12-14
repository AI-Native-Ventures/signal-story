import { createFileRoute } from "@tanstack/react-router";

import { AppSettingsServices } from "@/ss/settings/AppSettingsServices";
import { ActivityLogPage } from "@/ss/settings/ActivityLogPage";

export const Route = createFileRoute("/settings/activity")({
  component: SettingsActivityRoute,
});

/** Settings, Activity log. */
function SettingsActivityRoute() {
  return (
    <AppSettingsServices>
      <ActivityLogPage />
    </AppSettingsServices>
  );
}
