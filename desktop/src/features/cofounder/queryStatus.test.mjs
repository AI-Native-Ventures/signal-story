import assert from "node:assert/strict";
import test from "node:test";

import { isFirstLoad } from "./queryStatus.ts";

test("a query working on its first answer is loading", () => {
  assert.equal(isFirstLoad({ isPending: true, fetchStatus: "fetching" }), true);
  assert.equal(isFirstLoad({ isPending: true, fetchStatus: "paused" }), true);
});

test("a switched-off query with no data is not loading", () => {
  // TanStack Query reports it as pending, with an idle fetch status.
  assert.equal(isFirstLoad({ isPending: true, fetchStatus: "idle" }), false);
});

test("a query that has answered is not loading", () => {
  assert.equal(
    isFirstLoad({ isPending: false, fetchStatus: "fetching" }),
    false,
  );
  assert.equal(isFirstLoad({ isPending: false, fetchStatus: "idle" }), false);
});
