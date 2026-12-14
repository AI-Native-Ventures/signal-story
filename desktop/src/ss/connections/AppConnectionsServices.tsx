import { openUrl } from "@tauri-apps/plugin-opener";
import { type ReactNode, useMemo } from "react";
import { useWhatsAppRelayUrl } from "@/features/whatsapp-outreach/whatsappOutreachQueries";
import { ssApi, ssApiBase } from "../auth/ssSession.ts";
import {
  type ConnectionsListResponse,
  type ConnectionsServices,
  ConnectionsServicesProvider,
  useConnectionsServices,
} from "./ConnectionsServices.tsx";
import { type ColonyWhatsApp, createWhatsAppApi } from "./whatsappServices.ts";

// The app's own connection services: the relay calls (signed as this device through `ssApi`), Colony's WhatsApp endpoints
// for the active company, and the system browser. Mounted by Settings and by the connection routes; a test or a parent
// that already provides services is left alone, so nothing here is reached with fakes.

/**
 * The services for one company. `relayUrl` is Colony's relay for the active company (where its `/api/whatsapp/*` calls
 * go); the webhook address given to Meta is built from the relay address Signal Story's own calls use (`ssApiBase`).
 */
export function createAppConnectionsServices(
  relayUrl: string | null,
  /** Replacements for the two outward calls, for tests. The app passes none. */
  parts: {
    colony?: ColonyWhatsApp;
    linkConnection?: (connectionId: string) => Promise<void>;
  } = {},
): ConnectionsServices {
  return {
    api: {
      list: async () => (await ssApi.connections()) as ConnectionsListResponse,
      ...createWhatsAppApi({
        relayUrl: () => relayUrl,
        publicOrigin: ssApiBase,
        linkConnection:
          parts.linkConnection ??
          ((connectionId) => ssApi.linkWhatsapp(connectionId)),
        colony: parts.colony,
      }),
    },
    openExternal: (url) => void openUrl(url),
  };
}

/** Provides the app's connection services to `children`, unless a parent already has. */
export function AppConnectionsServices({ children }: { children: ReactNode }) {
  const provided = useConnectionsServices();
  if (provided) return <>{children}</>;
  return <OwnServices>{children}</OwnServices>;
}

function OwnServices({ children }: { children: ReactNode }) {
  const relayUrl = useWhatsAppRelayUrl();
  const value = useMemo(
    () => createAppConnectionsServices(relayUrl),
    [relayUrl],
  );
  return (
    <ConnectionsServicesProvider value={value}>
      {children}
    </ConnectionsServicesProvider>
  );
}
