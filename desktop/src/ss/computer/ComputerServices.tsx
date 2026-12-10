import { createContext, type ReactNode, useContext } from "react";
import type { ComputerApi, NativeHost } from "./types.ts";

/**
 * What the computer screens need from the app: the relay calls (signed requests), the native host, and who is signed in.
 * The app shell (Task 12) wraps the routes in `ComputerServicesProvider` once sign-in has produced them; the routes
 * read them here and so never import the sign-in or the Tauri bridge themselves.
 */
export type ComputerServices = {
  api: ComputerApi;
  host: NativeHost;
  /** Under step 1 of the first run: "Ada M.". */
  signedInAs: string;
  /** A newer app version on the canary channel (Task 20). */
  updateTo?: string;
  onUpdate?: () => void;
};

const Services = createContext<ComputerServices | undefined>(undefined);

export function ComputerServicesProvider({
  value,
  children,
}: {
  value: ComputerServices;
  children: ReactNode;
}) {
  return <Services.Provider value={value}>{children}</Services.Provider>;
}

/** The services, or `undefined` when no provider is above (a route opened before sign-in). */
export function useComputerServices(): ComputerServices | undefined {
  return useContext(Services);
}
