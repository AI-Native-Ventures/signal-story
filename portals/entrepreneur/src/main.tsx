// The entrepreneur portal app: React 19, TanStack Router, the Signal Story library only, light only.
// Routes are not wired yet (src/app/routes.ts is empty until P5-T43 and P5-T44 add the route files): until then the app is
// the guarded frame, and screens are checked in the harness (harness/main.tsx, port 5644).
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { setSignedOutHandler } from "./app/api.ts";
import { createAppRouter } from "./app/router.tsx";
import { routeFactories } from "./app/routes.ts";
import { SessionProvider, handleSignedOut, sessionStore } from "./app/session.tsx";
import "./library-css.ts";

const router = createAppRouter({ store: sessionStore, routes: routeFactories });

// A 401 on any call ends the session on this phone and goes to sign in.
setSignedOutHandler(() => handleSignedOut(sessionStore, (to) => router.navigate({ to })));

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <SessionProvider store={sessionStore}>
      <RouterProvider router={router} />
    </SessionProvider>
  </StrictMode>,
);
