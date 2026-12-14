// The one place the app is put together: the session store (GET /me, its 401 an answer), the router with its guard, the
// signed-out handler (a 401 on any other call clears the session and goes to /sign-in) and the page language. main.tsx and
// the tests both call it, so deleting any of those parts from here fails a named test in app.test.tsx.
import { setSignedOutHandler } from "./api.ts";
import { applyLanguage } from "./i18n.ts";
import { createAppRouter } from "./router.tsx";
import type { AppRouterOptions } from "./router.tsx";
import { createTeamSessionStore, handleSignedOut } from "./session.tsx";

export type PortalAppOptions = Omit<AppRouterOptions, "store">;

export function createPortalApp({ routes, history }: PortalAppOptions) {
  const store = createTeamSessionStore();
  const router = createAppRouter({ store, routes, history });

  // A 401 on any call but /me and /auth/*: the session ended (signed out here or on another phone).
  setSignedOutHandler(() => handleSignedOut(store, (to) => router.navigate({ to })));

  // The page speaks the person's language (screen readers pronounce by it) as soon as the session says which.
  store.subscribe(() => {
    const state = store.get();
    if (state.status === "signedIn") applyLanguage(state.session.language);
  });

  return { router, store };
}

export type PortalApp = ReturnType<typeof createPortalApp>;
