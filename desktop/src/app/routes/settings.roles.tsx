import { createFileRoute, useNavigate } from "@tanstack/react-router";

import { AppSettingsServices } from "@/ss/settings/AppSettingsServices";
import { RolesPage } from "@/ss/settings/RolesPage";

export const Route = createFileRoute("/settings/roles")({
  component: SettingsRolesRoute,
});

/** Settings, What each role can do (it sits under People and access). */
function SettingsRolesRoute() {
  const navigate = useNavigate();
  return (
    <AppSettingsServices>
      <RolesPage onBack={() => void navigate({ to: "/settings/people" })} />
    </AppSettingsServices>
  );
}
