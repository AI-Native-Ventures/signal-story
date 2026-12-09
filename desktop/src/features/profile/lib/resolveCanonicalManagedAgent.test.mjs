import assert from "node:assert/strict";
import test from "node:test";

import { resolveCanonicalManagedAgent } from "./useCanonicalManagedAgentProfile.ts";

const LIVE_PK = "b".repeat(64);
const HISTORICAL_PK = "c".repeat(64);

function agent(overrides = {}) {
  return {
    name: "Instance",
    pubkey: LIVE_PK,
    personaId: "persona-1",
    status: "stopped",
    ...overrides,
  };
}

test("a persona target resolves to the active instance", () => {
  const stopped = agent({ pubkey: HISTORICAL_PK, status: "stopped" });
  const live = agent({ pubkey: LIVE_PK, status: "running" });

  const resolved = resolveCanonicalManagedAgent({
    directManagedAgent: undefined,
    personaInstances: [stopped, live],
    pubkey: undefined,
  });

  assert.equal(resolved, live);
});

test("an explicit stopped instance pins the exact record over canonicalization", () => {
  const requested = agent({ pubkey: HISTORICAL_PK, status: "stopped" });
  const live = agent({ pubkey: LIVE_PK, status: "running" });

  const resolved = resolveCanonicalManagedAgent({
    directManagedAgent: requested,
    personaInstances: [requested, live],
    pubkey: HISTORICAL_PK,
  });

  assert.equal(resolved, requested);
});

test("explicit navigation keeps a directly opened active instance exact", () => {
  // The panel's own default: an access edit must target the clicked instance,
  // not an alphabetically-earlier active sibling.
  const sibling = agent({ name: "Alpha", pubkey: LIVE_PK, status: "running" });
  const clicked = agent({
    name: "Zulu",
    pubkey: HISTORICAL_PK,
    status: "running",
  });

  const resolved = resolveCanonicalManagedAgent({
    directManagedAgent: clicked,
    personaInstances: [sibling, clicked],
    pubkey: HISTORICAL_PK,
  });

  assert.equal(resolved, clicked);
});

for (const instances of [[], [agent({ status: "running" })]]) {
  test(`relay-only A never resolves to local sibling B (${instances.length} siblings)`, () => {
    assert.equal(
      resolveCanonicalManagedAgent({
        directManagedAgent: undefined,
        personaInstances: instances,
        pubkey: HISTORICAL_PK,
      }),
      undefined,
    );
  });
}
