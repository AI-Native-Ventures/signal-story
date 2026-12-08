import assert from "node:assert/strict";
import test from "node:test";

import { discoveryStartRelayErrorDetails } from "./discoveryStartRelayErrorDetails.ts";

test("campaign start copy details include bridge response text", () => {
  assert.equal(
    discoveryStartRelayErrorDetails(
      new Error("relay returned 400: too many filters: maximum is 10"),
    ),
    'error="relay returned 400: too many filters: maximum is 10"',
  );
});

test("campaign start copy details omit unrelated thrown text", () => {
  assert.equal(
    discoveryStartRelayErrorDetails(new Error("identity path contains secret")),
    null,
  );
});

test("campaign start copy details bound relay response text", () => {
  const details = discoveryStartRelayErrorDetails(
    new Error(`relay returned 400: ${"x".repeat(700)}`),
  );

  assert.ok(details);
  assert.ok(details.length < 540);
  assert.ok(details.endsWith('..."'));
});
