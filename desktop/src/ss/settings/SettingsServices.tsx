import { type ReactNode, createContext, useContext } from "react";
import type { SettingsServices } from "./types.ts";

// What the Settings pages need from the app: the relay calls and what to do when this computer was signed out. The app shell
// (or a route, see AppSettingsServices) provides it; the pages read it here and so never import the sign-in or the Tauri
// bridge themselves, and a test passes a fake.

const Services = createContext<SettingsServices | undefined>(undefined);

export function SettingsServicesProvider({
  value,
  children,
}: {
  value: SettingsServices;
  children: ReactNode;
}) {
  return <Services.Provider value={value}>{children}</Services.Provider>;
}

/** The services, or `undefined` when no provider is above. */
export function useSettingsServices(): SettingsServices | undefined {
  return useContext(Services);
}
