import assert from "node:assert/strict";
import test from "node:test";

import { advanceCoverage, MAX_COVERAGE_STREAMS } from "./discoveryCoverage.ts";

test("coverage moves an updated area to the newest slot and stays bounded", () => {
  let coverage = [];
  for (let index = 0; index < MAX_COVERAGE_STREAMS + 10; index += 1) {
    coverage = advanceCoverage(coverage, `query-${index}`, 20, null);
  }

  assert.equal(coverage.length, MAX_COVERAGE_STREAMS);
  assert.equal(coverage[0].queryKey, "query-10");
  assert.equal(coverage.at(-1).queryKey, `query-${MAX_COVERAGE_STREAMS + 9}`);

  coverage = advanceCoverage(coverage, "query-10", 40, "provider_end");

  assert.equal(coverage.length, MAX_COVERAGE_STREAMS);
  assert.equal(coverage.at(-1).queryKey, "query-10");
  assert.equal(coverage.at(-1).nextSkip, 40);
  assert.equal(coverage.at(-1).terminalReason, "provider_end");
});
