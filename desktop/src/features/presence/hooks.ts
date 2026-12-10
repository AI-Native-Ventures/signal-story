import { useQuery } from "@tanstack/react-query";

import { useRelayConnection } from "@/shared/api/useRelayConnection";
import { getPresence } from "@/shared/api/tauri";
import { normalizePubkey } from "@/shared/lib/pubkey";
import { useFocusedRefetchInterval } from "@/shared/lib/useDocumentVisible";
import type { PresenceLookup } from "@/shared/api/types";

/** Keeps focused polling for presence at the established 60-second backstop cadence. */
export const PRESENCE_REFETCH_INTERVAL_MS = 60_000;
/** Suppresses the focus refetch until presence data is genuinely stale. */
export const PRESENCE_FOCUS_STALE_TIME_MS = 5 * 60_000;

/** Focus-refetch policy for the presence query; consumed by focusRefetchPolicy.test.mjs. */
export const presenceFocusRefetchPolicy = {
  staleTime: PRESENCE_FOCUS_STALE_TIME_MS,
  refetchOnWindowFocus: false,
} as const;

function normalizePubkeys(pubkeys: string[]) {
  return [...new Set(pubkeys.map((pubkey) => normalizePubkey(pubkey)))]
    .filter((pubkey) => pubkey.length > 0)
    .sort();
}

/** Canonical normalized key shared by observers and action-time readers. */
export function presenceQueryKey(pubkeys: string[]) {
  return ["presence", ...normalizePubkeys(pubkeys)] as const;
}

/**
 * Read-only presence lookup for other people and agents. The self-status
 * session, heartbeat and live subscription were removed in the first cut.
 */
export function usePresenceQuery(
  pubkeys: string[],
  options?: {
    enabled?: boolean;
  },
) {
  const normalizedPubkeys = normalizePubkeys(pubkeys);
  const enabled = (options?.enabled ?? true) && normalizedPubkeys.length > 0;
  const connectionState = useRelayConnection();
  const connected = connectionState === "connected";
  const refetchInterval = useFocusedRefetchInterval(
    connected ? PRESENCE_REFETCH_INTERVAL_MS : false,
  );

  return useQuery<PresenceLookup>({
    enabled,
    queryKey: presenceQueryKey(normalizedPubkeys),
    queryFn: () => getPresence(normalizedPubkeys),
    refetchInterval,
    ...presenceFocusRefetchPolicy,
  });
}
