import { t } from "@signal-story/i18n";
import { useQuery } from "@tanstack/react-query";
import { ConnCloudflareScreen } from "../screens/ConnCloudflare.tsx";
import { connCloudflareVmFromRow } from "../screens/ConnCloudflare.vm.ts";
import type { ConnectionRowLike } from "../screens/ConnDetail.vm.ts";
import { ConnGitHubScreen } from "../screens/ConnGitHub.tsx";
import { connGitHubVmFromRow } from "../screens/ConnGitHub.vm.ts";
import { ConnMessage } from "../screens/ConnMessage.tsx";
import {
  type ConnectionsServices,
  useConnectionsServices,
} from "./ConnectionsServices.tsx";

// The connection pages the routes mount: read the account's row from the relay, then draw it. The page is derived from the
// query's data on every render (nothing is copied into state), so a later check shows up on the next refetch.

/** How often a page asks again, in milliseconds. The relay checks each account every 15 minutes. */
export const REFRESH_MS = 60_000;

/** The `GET /api/ss/connections` row for `kind`, with the load state. */
export function useConnectionRow(services: ConnectionsServices, kind: string) {
  const query = useQuery({
    queryKey: ["ss", "connections"],
    queryFn: () => services.api.list(),
    refetchInterval: REFRESH_MS,
  });
  const row: ConnectionRowLike | undefined = query.data?.rows.find(
    (r) => r.kind === kind,
  );
  return { query, row };
}

/** Settings, Connections, GitHub. */
export function ConnGitHubPage() {
  const services = useConnectionsServices();
  if (!services) return null;
  return <ConnGitHubLoaded services={services} />;
}

function ConnGitHubLoaded({ services }: { services: ConnectionsServices }) {
  const { query, row } = useConnectionRow(services, "github");
  if (query.isError && !row) {
    return (
      <ConnMessage
        title={t("connGithub.title")}
        message={t("connDetail.loadFailed")}
      />
    );
  }
  if (!query.data) return null;
  if (!row || row.status === "not_connected") {
    return (
      <ConnMessage
        title={t("connGithub.title")}
        message={t("connDetail.notConnected")}
      />
    );
  }
  return (
    <ConnGitHubScreen
      vm={connGitHubVmFromRow(row)}
      onOpenExternal={services.openExternal}
    />
  );
}

/** Settings, Connections, Cloudflare. */
export function ConnCloudflarePage() {
  const services = useConnectionsServices();
  if (!services) return null;
  return <ConnCloudflareLoaded services={services} />;
}

function ConnCloudflareLoaded({ services }: { services: ConnectionsServices }) {
  const { query, row } = useConnectionRow(services, "cloudflare");
  if (query.isError && !row) {
    return (
      <ConnMessage
        title={t("connCloudflare.title")}
        message={t("connDetail.loadFailed")}
      />
    );
  }
  if (!query.data) return null;
  if (!row || row.status === "not_connected") {
    return (
      <ConnMessage
        title={t("connCloudflare.title")}
        message={t("connDetail.notConnected")}
      />
    );
  }
  return (
    <ConnCloudflareScreen
      vm={connCloudflareVmFromRow(row)}
      onOpenExternal={services.openExternal}
    />
  );
}
