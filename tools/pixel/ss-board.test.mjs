import assert from "node:assert/strict";
import { test } from "node:test";
import { boardOf } from "./ss-board.mjs";

test("a key is its own board unless REF_SELECTORS says it crops another", () => {
  const refs = {
    "admin/AgentsControlBanner": { board: "AgentsControl" },
    "admin/Other": {},
  };
  assert.deepEqual(boardOf("admin/SignIn", refs), {
    surface: "admin",
    board: "SignIn",
    path: "admin/SignIn",
  });
  assert.equal(boardOf("admin/Other", refs).path, "admin/Other");
  assert.deepEqual(boardOf("admin/AgentsControlBanner", refs), {
    surface: "admin",
    board: "AgentsControl",
    path: "admin/AgentsControl",
  });
});
