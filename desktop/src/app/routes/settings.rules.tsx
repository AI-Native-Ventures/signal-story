import { createFileRoute } from "@tanstack/react-router";

import { ssApi } from "@/ss/auth/ssSession";
import { RulesTimersRoute } from "@/ss/settings/rules/RulesTimersRoute";

export const Route = createFileRoute("/settings/rules")({
  component: SettingsRulesRoute,
});

/** Settings, Rules and timers: quiet owners, failed payments, posts, sending and free previews, saved through the relay. */
function SettingsRulesRoute() {
  return <RulesTimersRoute api={ssApi} />;
}
