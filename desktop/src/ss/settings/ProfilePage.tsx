import { t } from "@signal-story/i18n";
import { useEffect, useState } from "react";
import { ProfileScreen } from "../screens/Profile.tsx";
import { SettingsFailed, SettingsLoading } from "./SettingsFailed.tsx";
import { useSettingsServices } from "./SettingsServices.tsx";
import { isSignedOut } from "./errors.ts";
import { toMePatch, toProfileVm } from "./profileVm.ts";
import type { SettingsApi } from "./types.ts";
import { useLoad } from "./useLoad.ts";

// Settings, My profile, connected to the relay: name, cell number and notices saved with the unsaved bar; a device signed out
// on its own; Sign out everywhere ends this app's session too, so the app goes back to Sign in.

export type ProfilePageProps = {
  /** The clock, for "Now" and "Yesterday". The app passes none. */
  now?: () => Date;
};

async function loadProfile(api: SettingsApi) {
  const [me, devices] = await Promise.all([api.me(), api.devices()]);
  return { me, devices: devices.devices };
}

export function ProfilePage({ now = () => new Date() }: ProfilePageProps) {
  const services = useSettingsServices();
  const api = services?.api;
  const [error, setError] = useState<string | undefined>();
  const { value, reload } = useLoad(
    () => (api ? loadProfile(api) : Promise.reject(new Error("no services"))),
    "profile",
  );
  const signedOut = (e: unknown) => {
    if (!isSignedOut(e)) return false;
    services?.onSignedOut();
    return true;
  };
  // A signed-out load hands over once, from an effect, never during render.
  const loadSignedOut = value.state === "failed" && isSignedOut(value.error);
  useEffect(() => {
    if (loadSignedOut) services?.onSignedOut();
  }, [loadSignedOut, services]);
  if (!api) return null;
  if (value.state === "loading")
    return (
      <SettingsLoading
        active="profile"
        heading={t("admin.profile.title")}
        label={t("admin.profile.errors.loading")}
      />
    );
  if (value.state === "failed") {
    if (loadSignedOut) return null;
    return (
      <SettingsFailed
        active="profile"
        heading={t("admin.profile.title")}
        message={t("admin.profile.errors.loadFailed")}
        retryLabel={t("admin.profile.errors.retry")}
        onRetry={() => void reload()}
      />
    );
  }
  const { me, devices } = value.data;
  return (
    <ProfileScreen
      vm={toProfileVm(me, devices, now(), { error })}
      onSave={async (patch) => {
        try {
          await api.updateMe(toMePatch(me, patch));
        } catch (e) {
          signedOut(e);
          throw e;
        }
        await reload();
      }}
      onSignOutDevice={(pubkey) => {
        setError(undefined);
        api
          .signOutDevice(pubkey)
          .then(() => reload())
          .catch((e) => {
            if (signedOut(e)) return;
            setError(t("admin.profile.errors.signOutFailed"));
          });
      }}
      onSignOutEverywhere={() => {
        setError(undefined);
        api
          .signOutEverywhere()
          .then(() => services?.onSignedOut())
          .catch((e) => {
            if (signedOut(e)) return;
            setError(t("admin.profile.errors.signOutFailed"));
          });
      }}
    />
  );
}
