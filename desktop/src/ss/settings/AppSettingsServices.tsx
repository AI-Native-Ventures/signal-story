import { type ReactNode, useMemo } from "react";
import { ssApi } from "../auth/ssSession.ts";
import { getSignInFlow } from "../auth/ssSession.ts";
import {
  SettingsServicesProvider,
  useSettingsServices,
} from "./SettingsServices.tsx";
import type { SettingsApi, SettingsServices } from "./types.ts";

// The app's own Settings services: the relay calls (signed as this device through `ssApi`), and "signed out" handed to the
// sign-in flow, which asks the relay who this computer is and so draws Sign in. A parent that already provides services (a
// test, a later shell) is left alone.

export function createAppSettingsServices(): SettingsServices {
  const api: SettingsApi = {
    admins: () => ssApi.admins(),
    changeRole: (adminId, role) => ssApi.changeAdminRole(adminId, role),
    roles: () => ssApi.roles(),
    me: () => ssApi.me(),
    updateMe: (patch) => ssApi.updateMe(patch),
    devices: () => ssApi.devices(),
    signOutDevice: (pubkey) => ssApi.signOutDevice(pubkey),
    signOutEverywhere: () => ssApi.signOutEverywhere(),
    activity: (query) => ssApi.activity(query),
    standin: () => ssApi.standin(),
    putSetting: (key, value) => ssApi.putSetting(key, value),
    inviteAdmin: (input) => ssApi.inviteAdmin(input),
  };
  return { api, onSignedOut: () => void getSignInFlow().recheck() };
}

/** Provides the app's Settings services to `children`, unless a parent already has. */
export function AppSettingsServices({ children }: { children: ReactNode }) {
  const provided = useSettingsServices();
  if (provided) return <>{children}</>;
  return <OwnServices>{children}</OwnServices>;
}

function OwnServices({ children }: { children: ReactNode }) {
  const value = useMemo(createAppSettingsServices, []);
  return (
    <SettingsServicesProvider value={value}>
      {children}
    </SettingsServicesProvider>
  );
}
