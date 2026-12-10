import assert from "node:assert/strict";
import test from "node:test";

import { pickProfileAgent } from "./pickProfileAgent.ts";

function agent(overrides = {}) {
  return {
    name: "Instance",
    pubkey: "a".repeat(64),
    status: "stopped",
    ...overrides,
  };
}

test("the shared profile target prefers the active persona instance", () => {
  const stopped = agent({
    name: "Earlier instance",
    pubkey: "a".repeat(64),
    status: "stopped",
  });
  const running = agent({
    name: "Current instance",
    pubkey: "b".repeat(64),
    status: "running",
  });

  assert.equal(pickProfileAgent([stopped, running]), running);
  assert.equal(pickProfileAgent([running, stopped]), running);
});

test("an empty roster yields undefined", () => {
  assert.equal(pickProfileAgent([]), undefined);
});
