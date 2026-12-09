import * as React from "react";

import { pickProfileAgent } from "@/features/agents/lib/pickProfileAgent";
import type { ManagedAgent } from "@/shared/api/types";
import { normalizePubkey } from "@/shared/lib/pubkey";

/**
 * An explicit public key always names exactly that identity, whether active,
 * stopped, or absent from this device's managed inventory. Only a persona
 * target may choose a representative instance. A persona link is
 * not an identity alias and never grants local management of a different key.
 */
export function resolveCanonicalManagedAgent(input: {
  directManagedAgent: ManagedAgent | undefined;
  personaInstances: readonly ManagedAgent[];
  pubkey: string | undefined;
}): ManagedAgent | undefined {
  const { directManagedAgent, personaInstances, pubkey } = input;
  if (pubkey) return directManagedAgent;
  return pickProfileAgent(personaInstances);
}

export function useCanonicalManagedAgentProfile(input: {
  managedAgents: readonly ManagedAgent[] | undefined;
  personaId: string | undefined;
  pubkey: string | undefined;
}) {
  const { managedAgents, personaId, pubkey } = input;
  const directManagedAgent = React.useMemo(() => {
    if (!pubkey) return undefined;
    const target = normalizePubkey(pubkey);
    return managedAgents?.find(
      (agent) => normalizePubkey(agent.pubkey) === target,
    );
  }, [managedAgents, pubkey]);
  // Explicit identity targets can use only their own local definition link.
  // Relay-only identities must not inherit a local persona's Start/Edit actions.
  const linkedPersonaId = pubkey ? directManagedAgent?.personaId : personaId;
  const personaInstances = React.useMemo(() => {
    if (!linkedPersonaId) {
      return directManagedAgent ? [directManagedAgent] : [];
    }
    return (managedAgents ?? []).filter(
      (agent) => agent.personaId === linkedPersonaId,
    );
  }, [directManagedAgent, linkedPersonaId, managedAgents]);
  const managedAgent = React.useMemo(
    () =>
      resolveCanonicalManagedAgent({
        directManagedAgent,
        personaInstances,
        pubkey,
      }),
    [directManagedAgent, personaInstances, pubkey],
  );
  return {
    linkedPersonaId,
    managedAgent,
  };
}
