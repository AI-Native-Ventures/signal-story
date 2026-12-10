import { useCallback, useEffect, useState } from "react";
import { SsApiError } from "../api/client.ts";
import { HomeScreen } from "../screens/Home.tsx";
import type { HomeVm } from "../screens/Home.vm.ts";
import type { HomeGo, HomeTarget } from "../screens/HomeParts.tsx";
import { HomeState } from "../screens/HomeState.tsx";
import { SECTION_PATHS } from "./sections.ts";

/** Where each link on Home goes. Search is not here: there is no search page yet. */
export const HOME_TARGET_PATHS: Readonly<Record<HomeTarget, string>> = {
  needs: SECTION_PATHS.needs,
  need: SECTION_PATHS.needs,
  agents: SECTION_PATHS.agents,
  entrepreneurs: SECTION_PATHS.entrepreneurs,
  clients: SECTION_PATHS.clients,
  find: SECTION_PATHS.leads,
  addEntrepreneur: SECTION_PATHS.entrepreneurs,
  prices: SECTION_PATHS.settings,
  noAddOn: SECTION_PATHS.clients,
};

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
};

/** The Home page: its figures from the relay, drawn by HomeScreen, with a loading, failed and not-allowed state. */
export function HomeRoute({ load, onOpen }: HomeRouteProps) {
  const { loaded, reload } = useHome(load);
  const go: HomeGo = useCallback(
    (target, _event, id) => {
      const base = HOME_TARGET_PATHS[target];
      onOpen(id === undefined ? base : `${base}/${id}`);
    },
    [onOpen],
  );
  if (loaded.state !== "ready")
    return <HomeState state={loaded.state} onRetry={reload} />;
  return <HomeScreen vm={loaded.vm} onGo={go} />;
}
