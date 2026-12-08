import { createFileRoute, notFound } from "@tanstack/react-router";

import { redirectToMapHome } from "@/app/navigation/cutScreenRedirect";

// `/$workSurface` matches any single-segment address. Only `/work` was ever a
// screen, and it is gone, so it goes to the map home; anything else is unknown.
export const Route = createFileRoute("/$workSurface")({
  beforeLoad: ({ params }) => {
    if (params.workSurface !== "work") {
      throw notFound();
    }
    redirectToMapHome();
  },
});
