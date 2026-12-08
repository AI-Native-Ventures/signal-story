import { createFileRoute } from "@tanstack/react-router";

import { redirectToMapHome } from "@/app/navigation/cutScreenRedirect";

export const Route = createFileRoute("/work/$workId")({
  beforeLoad: redirectToMapHome,
});
