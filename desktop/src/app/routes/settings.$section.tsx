import { Navigate, createFileRoute } from "@tanstack/react-router";

import {
  SETTINGS_PATHS,
  SettingsHolding,
  isHeldSetting,
  settingsItemAt,
  useSettingsCanary,
} from "@/ss/settings/SettingsLayout";

export const Route = createFileRoute("/settings/$section")({
  component: SettingsHeldRoute,
});

/**
 * A Settings item that is not built yet. On a canary build it opens its holding page; on any other build the item is switched off
 * in the list, and an address typed or kept from before goes to Settings. Built items have routes of their own, which win
 * over this one.
 */
function SettingsHeldRoute() {
  const { section } = Route.useParams();
  const canary = useSettingsCanary();
  const id = settingsItemAt(`/settings/${section}`);
  if (
    id === null ||
    !isHeldSetting(id) ||
    SETTINGS_PATHS[id] !== `/settings/${section}`
  )
    return <Navigate to="/settings" replace />;
  if (!canary) return <Navigate to="/settings" replace />;
  return <SettingsHolding id={id} />;
}
