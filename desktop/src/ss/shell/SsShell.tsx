import { type AdminNavId, AdminNavRoutingProvider } from "@signal-story/ui";
import { type MouseEvent, type ReactNode, useMemo } from "react";
import {
  type ComputerServices,
  ComputerServicesProvider,
} from "../computer/ComputerServices.tsx";
import { SettingsNavProvider } from "../settings/SettingsLayout.tsx";
import { disabledSections, pathFor } from "./routing.ts";

/**
 * The Signal Story app shell: what sits around every Signal Story page. The pages draw their own admin frame and nav (each
 * board does), so the shell draws nothing; it gives the nav its routing (where each of the 15 items goes, which are switched
 * off on this build) and provides the services the pages read.
 *
 * To add a provider for a later phase, add one entry to `Providers` below and nothing else. Computers (P1-T14b) plug in
 * through the `services` prop, which `app/routes/root.tsx` fills from `ss/shell/appServices.ts`.
 */
export type SsShellProps = {
  /** Called for a plain left click on a nav item, with the address to open. The router glue owns the navigation. */
  onNavigate: (path: string) => void;
  /** This build is a canary one: held sections are open (as holding pages) instead of switched off. */
  canary: boolean;
  /** What the computer screens need (`/first-run`, Settings). Absent until the app has built it. */
  services?: ComputerServices;
  children: ReactNode;
};

function Providers({
  services,
  children,
}: {
  services?: ComputerServices;
  children: ReactNode;
}) {
  // One entry per provider, outermost first. Later phases add theirs here.
  if (services !== undefined) {
    return (
      <ComputerServicesProvider value={services}>
        {children}
      </ComputerServicesProvider>
    );
  }
  return <>{children}</>;
}

export function SsShell({
  onNavigate,
  canary,
  services,
  children,
}: SsShellProps) {
  const routing = useMemo(
    () => ({
      disabled: disabledSections(canary),
      href: (id: AdminNavId) => `#${pathFor(id)}`,
      onNavigate: (id: AdminNavId, event: MouseEvent<HTMLElement>) => {
        event.preventDefault();
        onNavigate(pathFor(id));
      },
    }),
    [canary, onNavigate],
  );
  return (
    <Providers services={services}>
      <AdminNavRoutingProvider value={routing}>
        <SettingsNavProvider canary={canary} onNavigate={onNavigate}>
          {children}
        </SettingsNavProvider>
      </AdminNavRoutingProvider>
    </Providers>
  );
}
