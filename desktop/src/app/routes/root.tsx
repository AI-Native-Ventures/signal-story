import {
  Navigate,
  Outlet,
  createRootRoute,
  useLocation,
  useRouter,
} from "@tanstack/react-router";
import { useCallback } from "react";

import { Holding } from "@/ss/screens/Holding";
import { useAppComputerServices } from "@/ss/shell/appServices";
import { isCanary } from "@/ss/shell/channel";
import { chooseRoute } from "@/ss/shell/routing";
import { SsShell } from "@/ss/shell/SsShell";

/** The Signal Story pages that stand alone: no admin frame or nav around them. */
const STANDALONE_PATHS = new Set(["/signin", "/first-run"]);

/**
 * Every Signal Story route sits in SsShell (the nav's routing and the computer services). A section that is not built yet
 * opens its holding page on a canary build and sends the person Home on any other.
 */
export function RootLayout({ canary = isCanary() }: { canary?: boolean }) {
  const { pathname } = useLocation();
  const router = useRouter();
  const services = useAppComputerServices();
  const open = useCallback(
    (path: string) => router.history.push(path),
    [router],
  );
  const choice = STANDALONE_PATHS.has(pathname)
    ? ({ kind: "page" } as const)
    : chooseRoute(pathname, canary);

  return (
    <SsShell onNavigate={open} canary={canary} services={services}>
      {choice.kind === "redirect" ? (
        <Navigate to="/" replace />
      ) : choice.kind === "holding" ? (
        <Holding
          section={choice.section}
          onHome={(event) => {
            event.preventDefault();
            open("/");
          }}
        />
      ) : (
        <Outlet />
      )}
    </SsShell>
  );
}

export const Route = createRootRoute({
  component: () => <RootLayout />,
});
