import { t } from "@signal-story/i18n";
import { useEffect } from "react";
import { RolesScreen } from "../screens/Roles.tsx";
import { SettingsFailed, SettingsLoading } from "./SettingsFailed.tsx";
import { useSettingsServices } from "./SettingsServices.tsx";
import { isSignedOut } from "./errors.ts";
import { toRolesVm } from "./rolesVm.ts";
import { useLoad } from "./useLoad.ts";

// Settings, What each role can do, connected to the relay: the matrix is what `GET /api/ss/roles` serves (read from
// `Role::allows`), drawn as it comes. Nothing here knows which role may do what.

export function RolesPage({ onBack }: { onBack: () => void }) {
  const services = useSettingsServices();
  const api = services?.api;
  const { value, reload } = useLoad(
    () => (api ? api.roles() : Promise.reject(new Error("no services"))),
    "roles",
  );
  // A signed-out load hands over once, from an effect, never during render.
  const loadSignedOut = value.state === "failed" && isSignedOut(value.error);
  useEffect(() => {
    if (loadSignedOut) services?.onSignedOut();
  }, [loadSignedOut, services]);
  if (!api) return null;
  if (value.state === "loading")
    return (
      <SettingsLoading
        active="people"
        heading={t("admin.roles.title")}
        label={t("admin.roles.errors.loading")}
      />
    );
  if (value.state === "failed") {
    if (loadSignedOut) return null;
    return (
      <SettingsFailed
        active="people"
        heading={t("admin.roles.title")}
        message={t("admin.roles.errors.loadFailed")}
        retryLabel={t("admin.roles.errors.retry")}
        onRetry={() => void reload()}
      />
    );
  }
  return <RolesScreen vm={toRolesVm(value.data)} onBack={onBack} />;
}
