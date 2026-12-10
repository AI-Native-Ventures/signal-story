import { createFileRoute } from "@tanstack/react-router";
import { FirstRunPage } from "@/ss/auth/FirstRunPage";

// "Set up this computer": where a signed-in computer with no computer row goes. Drawn without the Colony shell.
export const Route = createFileRoute("/first-run")({
  component: FirstRunPage,
});
