import type { ReactNode } from "react";
import { Holding } from "../screens/Holding.tsx";

/**
 * The Settings route's body: the holding page at `/settings` itself (until P1-T13 builds Settings), the outlet for a page
 * below it. The router glue passes the pathname and the outlet, so this stays testable without a router.
 */
export function SettingsIndex({
  pathname,
  outlet,
}: {
  pathname: string;
  outlet: ReactNode;
}) {
  const atIndex = pathname === "/settings" || pathname === "/settings/";
  return atIndex ? <Holding section="settings" /> : <>{outlet}</>;
}
