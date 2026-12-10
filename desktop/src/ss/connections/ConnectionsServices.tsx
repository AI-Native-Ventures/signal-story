import { createContext, type ReactNode, useContext } from "react";
import type { ConnectionRowLike } from "../screens/ConnDetail.vm.ts";

/** `GET /api/ss/connections`, as far as the connection pages read it. */
export type ConnectionsListResponse = {
  rows: ConnectionRowLike[];
};

/** The relay calls the connection pages make. The app wires these to `ssApi` (signed requests); tests pass fakes. */
export type ConnectionsApi = {
  /** `GET /api/ss/connections`. */
  list(): Promise<ConnectionsListResponse>;
};

/**
 * What the connection pages need from the app: the relay calls and a way to open an address in the browser. The app shell
 * wraps the routes in `ConnectionsServicesProvider` once sign-in has produced them; the routes read them here and so
 * never import the sign-in or the Tauri bridge themselves.
 */
export type ConnectionsServices = {
  api: ConnectionsApi;
  /** Opens an address in the system browser. */
  openExternal?: (url: string) => void;
};

const Services = createContext<ConnectionsServices | undefined>(undefined);

export function ConnectionsServicesProvider({
  value,
  children,
}: {
  value: ConnectionsServices;
  children: ReactNode;
}) {
  return <Services.Provider value={value}>{children}</Services.Provider>;
}

/** The services, or `undefined` when no provider is above (a route opened before sign-in). */
export function useConnectionsServices(): ConnectionsServices | undefined {
  return useContext(Services);
}
