import { createFileRoute } from "@tanstack/react-router";

import { redirectToMapHome } from "@/app/navigation/cutScreenRedirect";

export const Route = createFileRoute("/today/reviews-empty")({
  beforeLoad: redirectToMapHome,
});
