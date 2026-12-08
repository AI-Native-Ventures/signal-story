import { createFileRoute } from "@tanstack/react-router";

import { redirectToMapHome } from "@/app/navigation/cutScreenRedirect";

// This address only ever showed the Today screen, which is gone.
export const Route = createFileRoute("/navigation/history")({
  beforeLoad: redirectToMapHome,
});
