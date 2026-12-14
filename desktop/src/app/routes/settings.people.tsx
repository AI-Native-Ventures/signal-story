import { createFileRoute, useNavigate } from "@tanstack/react-router";

import { AppSettingsServices } from "@/ss/settings/AppSettingsServices";
import { PeoplePage } from "@/ss/settings/PeoplePage";

export const Route = createFileRoute("/settings/people")({
  component: SettingsPeopleRoute,
});

/** Settings, People and access. */
function SettingsPeopleRoute() {
  const navigate = useNavigate();
  return (
    <AppSettingsServices>
      <PeoplePage
        onOpenRoles={() => void navigate({ to: "/settings/roles" })}
      />
    </AppSettingsServices>
  );
}
