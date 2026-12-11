// Every screen's route, found by glob so a screen task never edits a shared file: a screen that has a route adds
// `src/screens/<Name>.route.ts` whose default export is a RouteFactory (router.tsx). The order is the file name's.
// Vite only (import.meta.glob): Node tests build the router with their own factories (createPortalApp), and
// tests/unit/routes.test.ts loads THIS file through a Vite server to prove the pattern.
// Routes are not wired yet: the wiring tasks (P5-T43 and P5-T44) add the route files with each screen's data hook, so this
// list is empty today and the app is the guarded frame.
import type { RouteFactory } from "./router.tsx";

const modules = import.meta.glob<{ default: RouteFactory }>("../screens/*.route.ts", { eager: true });

export const routeFactories: RouteFactory[] = Object.keys(modules)
  .sort()
  .map((file) => (modules[file] as { default: RouteFactory }).default);
