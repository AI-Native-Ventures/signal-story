import { createFileRoute, redirect } from "@tanstack/react-router";

// The agents directory is gone. An address that named one agent still lands on
// that agent's page (the Team member page renders the same agent page); an old
// profile-panel address opens the profile on the map home; the list goes to Team.
export const Route = createFileRoute("/agents")({
  validateSearch: (search: Record<string, unknown>) => ({
    agent:
      typeof search.agent === "string" && search.agent.length > 0
        ? search.agent
        : undefined,
    profile:
      typeof search.profile === "string" && search.profile.length > 0
        ? search.profile
        : undefined,
  }),
  beforeLoad: ({ search }) => {
    if (search.agent) {
      throw redirect({
        params: { memberPubkey: search.agent.toLowerCase() },
        replace: true,
        to: "/team/detail/$memberPubkey",
      });
    }
    if (search.profile) {
      throw redirect({
        replace: true,
        search: { profile: search.profile },
        to: "/",
      });
    }
    throw redirect({ replace: true, to: "/team" });
  },
});
