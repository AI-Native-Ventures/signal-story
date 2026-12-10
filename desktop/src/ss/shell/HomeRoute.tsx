import { useCallback, useEffect, useMemo, useState } from "react";
import { SsApiError } from "../api/client.ts";
import { HomeScreen } from "../screens/Home.tsx";
import type { HomeVm } from "../shared/home.ts";
import {
  HOME_TARGET_PATHS,
  type HomeTarget,
  homePath,
} from "../shared/homeTargets.ts";
import type { HomeGo } from "../screens/HomeParts.tsx";
import { HomeState } from "../screens/HomeState.tsx";
import { isCanary } from "./channel.ts";
import { heldSectionAt } from "./routing.ts";

/**
 * The link targets that are not open on this build: those whose section is held, unless this is a canary build (where they
 * open the holding page). Home draws them switched off, so a click never bounces silently back to Home.
 */
export function unavailableTargets(canary: boolean): ReadonlySet<HomeTarget> {
  if (canary) return new Set();
  return new Set(
    (Object.keys(HOME_TARGET_PATHS) as HomeTarget[]).filter(
      (target) => heldSectionAt(HOME_TARGET_PATHS[target]) !== null,
    ),
  );
}

type Loaded =
  | { state: "loading" }
  | { state: "failed" }
  | { state: "forbidden" }
  | { state: "ready"; vm: HomeVm };

/** Loads Home's figures once, and again on `reload`. A newer request wins over an older one still in flight. */
export function useHome(load: () => Promise<HomeVm>): {
  loaded: Loaded;
  reload: () => void;
} {
  const [loaded, setLoaded] = useState<Loaded>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    // The attempt number is what makes this run again.
    void attempt;
    let current = true;
    setLoaded({ state: "loading" });
    load().then(
      (vm) => {
        if (current) setLoaded({ state: "ready", vm });
      },
      (error: unknown) => {
        if (!current) return;
        const forbidden = error instanceof SsApiError && error.status === 403;
        setLoaded({ state: forbidden ? "forbidden" : "failed" });
      },
    );
    return () => {
      current = false;
    };
  }, [load, attempt]);
  return { loaded, reload: useCallback(() => setAttempt((n) => n + 1), []) };
}

export type HomeRouteProps = {
  /** `ssApi.home` in the app. */
  load: () => Promise<HomeVm>;
  /** Open an address (the router glue). */
  onOpen: (path: string) => void;
  /** This build is a canary one. Defaults to the build's own channel. */
  canary?: boolean;
};

/** The Home page: its figures from the relay, drawn by HomeScreen, with a loading, failed and not-allowed state. */
export function HomeRoute({
  load,
  onOpen,
  canary = isCanary(),
}: HomeRouteProps) {
  const { loaded, reload } = useHome(load);
  const go: HomeGo = useCallback(
    (target, _event, id) => onOpen(homePath(target, id)),
    [onOpen],
  );
  const unavailable = useMemo(() => unavailableTargets(canary), [canary]);
  if (loaded.state !== "ready")
    return <HomeState state={loaded.state} onRetry={reload} />;
  return <HomeScreen vm={loaded.vm} onGo={go} unavailable={unavailable} />;
}
