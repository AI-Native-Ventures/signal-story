import assert from "node:assert/strict";
import test from "node:test";

import { FUNCTION_ORDER } from "./functions.ts";
import { companyMapPartClickAction } from "./companyMapPartAction.ts";

const HEAD = "a".repeat(64);
const filled = (functionId) => ({
  functionId,
  state: "filled",
  leadPubkey: HEAD,
});
const empty = (functionId) => ({
  functionId,
  state: "empty",
  leadPubkey: null,
});
const covered = (functionId) => ({
  functionId,
  state: "covered_by_scout",
  leadPubkey: null,
});

test("Sales opens its jobs whether or not it has a head", () => {
  for (const slot of [filled("sales"), empty("sales"), covered("sales")]) {
    assert.deepEqual(companyMapPartClickAction({ functionId: "sales", slot }), {
      kind: "toggle-jobs",
    });
  }
});

test("every other part with a head opens the chat with that head", () => {
  for (const functionId of FUNCTION_ORDER.filter((id) => id !== "sales")) {
    assert.deepEqual(
      companyMapPartClickAction({ functionId, slot: filled(functionId) }),
      { kind: "open-head-chat", headPubkey: HEAD },
    );
  }
});

test("a part with no head shows its card: hire step or who covers it", () => {
  for (const functionId of FUNCTION_ORDER.filter((id) => id !== "sales")) {
    assert.deepEqual(
      companyMapPartClickAction({ functionId, slot: empty(functionId) }),
      { kind: "show-card" },
    );
    assert.deepEqual(
      companyMapPartClickAction({ functionId, slot: covered(functionId) }),
      { kind: "show-card" },
    );
  }
});

test("a head that did not start keeps the card so Retry start stays reachable", () => {
  assert.deepEqual(
    companyMapPartClickAction({
      functionId: "finance",
      headStartFailed: true,
      slot: filled("finance"),
    }),
    { kind: "show-card" },
  );
});

test("a filled slot without a lead pubkey never opens a chat", () => {
  assert.deepEqual(
    companyMapPartClickAction({
      functionId: "brand",
      slot: { functionId: "brand", state: "filled", leadPubkey: null },
    }),
    { kind: "show-card" },
  );
});
