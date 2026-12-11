// The app's router: TanStack Router with one guard on the root route. Before any page opens it asks the session store who
// is signed in (GET /api/ss/team/me, once) and, when the page is not theirs, redirects to the page their nextStep is about
// (guards.ts). Screens bring their own route as a factory (routes.ts), so adding a screen never edits this file.
import { Outlet, createRootRoute, createRoute, createRouter, redirect } from "@tanstack/react-router";
import type { AnyRoute, RouterHistory } from "@tanstack/react-router";
import { redirectFor } from "./guards.ts";
import { LoadError, NotFound } from "./pages.tsx";
import type { SessionStore } from "./session.tsx";

/** A screen's route, built under the root: `(root) => createRoute({ getParentRoute: () => root, path, component })`. */
export type RouteFactory = (root: AnyRoute) => AnyRoute;

/**
 * The frame every route draws inside: one phone column, 390 wide at most, centred, light only. A screen brings its own top
 * bar and footer (PhoneShell), so the frame adds nothing but the width.
 */
export function Shell() {
  return (
    <div
      style={{
        maxWidth: "var(--ss-layout-phone-board-width)",
        margin: "0 auto",
        minHeight: "100dvh",
        background: "var(--ss-color-surface)",
        color: "var(--ss-color-ink)",
      }}
    >
      <Outlet />
    </div>
  );
}

export type AppRouterOptions = {
  store: SessionStore;
  routes: readonly RouteFactory[];
  /** Tests pass a memory history. */
  history?: RouterHistory;
};

export function createAppRouter({ store, routes, history }: AppRouterOptions) {
  const root = createRootRoute({
    component: Shell,
    // Runs before every page, on every navigation: the guard.
    beforeLoad: async ({ location }) => {
      const state = await store.ensure();
      const to = redirectFor(state.status === "signedIn" ? state.session.nextStep : null, location.pathname);
      if (to !== null && to !== location.pathname) throw redirect({ to, replace: true });
    },
    // GET /me failed for a reason that is not "signed out" (a flaky network, a server error): say so and offer a retry.
    errorComponent: LoadError,
    // A path nobody drew: the guard has already sent a person off pages that are not theirs; this is a typo inside theirs.
    notFoundComponent: NotFound,
  });
  // "/" has no page of its own: the guard above always redirects it (apply page, sign in, or the person's step).
  const index = createRoute({ getParentRoute: () => root, path: "/", component: () => null });
  return createRouter({
    routeTree: root.addChildren([index, ...routes.map((make) => make(root))]),
    history,
    defaultPreload: false,
  });
}

export type AppRouter = ReturnType<typeof createAppRouter>;
