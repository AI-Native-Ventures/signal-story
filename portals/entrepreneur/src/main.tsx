// The entrepreneur portal app: React 19, TanStack Router, the Signal Story library only, light only.
// Routes are not wired yet (src/app/routes.ts is empty until P5-T43 and P5-T44 add the route files): until then the app is
// the guarded frame, and screens are checked in the harness (harness/main.tsx, port 5644).
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createPortalApp } from "./app/app.tsx";
import { routeFactories } from "./app/routes.ts";
import { SessionProvider } from "./app/session.tsx";
import "./library-css.ts";

const app = createPortalApp({ routes: routeFactories });

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof app.router;
  }
}

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <SessionProvider store={app.store}>
      <RouterProvider router={app.router} />
    </SessionProvider>
  </StrictMode>,
);
