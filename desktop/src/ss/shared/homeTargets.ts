import { SECTION_PATHS } from "./sections.ts";

/** Where a link on Home goes. */
export type HomeTarget =
  | "needs"
  | "need"
  | "agents"
  | "entrepreneurs"
  | "clients"
  | "find"
  | "addEntrepreneur"
  | "prices"
  | "noAddOn";

/**
 * The address of each target, from the same map the router uses (`sections.ts`), so a link's `href` and the place a click
 * goes are one thing. Search is not here: there is no search page yet.
 */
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

/** The router address of a target, with the item's id below it when there is one ("/needs/need-1"). */
export function homePath(target: HomeTarget, id?: string): string {
  const base = HOME_TARGET_PATHS[target];
  return id === undefined ? base : `${base}/${id}`;
}
