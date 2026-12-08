import assert from "node:assert/strict";
import test from "node:test";

import {
  otherUnreadWorkspaceIds,
  workspaceHasUnreadDot,
} from "./workspaceUnread.ts";

const workspaces = [
  { id: "a", name: "A", relayUrl: "ws://a" },
  { id: "b", name: "B", relayUrl: "ws://b" },
  { id: "c", name: "C", relayUrl: "ws://c" },
];

test("only an observed workspace with unread shows a dot", () => {
  assert.equal(
    workspaceHasUnreadDot({ state: "ready", hasUnread: true }),
    true,
  );
  assert.equal(
    workspaceHasUnreadDot({ state: "ready", hasUnread: false }),
    false,
  );
  for (const state of ["unknown", "loading", "error"]) {
    assert.equal(workspaceHasUnreadDot({ state, hasUnread: true }), false);
  }
  assert.equal(workspaceHasUnreadDot(undefined), false);
});

test("the workspace you are in never shows a dot", () => {
  const ids = otherUnreadWorkspaceIds(workspaces, "a", {
    a: { state: "ready", hasUnread: true },
    b: { state: "ready", hasUnread: true },
    c: { state: "ready", hasUnread: false },
  });
  assert.deepEqual([...ids], ["b"]);
});

test("no other workspace with unread means no ids", () => {
  const ids = otherUnreadWorkspaceIds(workspaces, "a", {
    b: { state: "loading", hasUnread: false },
    c: { state: "error", hasUnread: false },
  });
  assert.equal(ids.size, 0);
});
