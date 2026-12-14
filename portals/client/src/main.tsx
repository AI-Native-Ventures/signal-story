// The client portal app: React 19, TanStack Router, the Signal Story library only, light only.
// Routes are not here yet: the wiring task (P3-T52) adds src/app/routes.ts and passes its routes to the root route below,
// together with each screen's data hook. Until then the app is the empty frame, and screens are checked in the harness
// (harness/main.tsx, port 5643).
import { RouterProvider, createRootRoute, createRouter } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { Shell } from "./app/Shell.tsx";
import "./library-css.ts";

const router = createRouter({ routeTree: createRootRoute({ component: Shell }) });

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <RouterProvider router={router} />
  </StrictMode>,
);
