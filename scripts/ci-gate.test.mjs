import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { gateProblems, NEEDED_JOBS } from "./ci-gate.mjs";

const script = path.join(path.dirname(fileURLToPath(import.meta.url)), "ci-gate.mjs");

/** A needs context: `changes` succeeded with these outputs and every lane has the given result (default skipped). */
function needs({ outputs = {}, results = {}, changes = "success" } = {}) {
  const context = {};
  for (const name of NEEDED_JOBS) context[name] = { result: "skipped", outputs: {} };
  context.changes = { result: changes, outputs };
  for (const [name, result] of Object.entries(results)) context[name] = { result, outputs: {} };
  return context;
}

const rustPlanned = { rust_changed: "true", rust: "true", postgres: "false" };

test("nothing changed: every lane skipped by the plan passes", () => {
  assert.deepEqual(gateProblems(needs()), []);
});

test("a lane the plan asked for and that succeeded passes, others skipped", () => {
  const context = needs({
    outputs: { ...rustPlanned, postgres: "true" },
    results: { "rust-lint": "success", "rust-test": "success", "postgres-test": "success" },
  });
  assert.deepEqual(gateProblems(context), []);
});

test("changes cancelled (runner never acquired) fails even though every lane is skipped", () => {
  const problems = gateProblems(needs({ changes: "cancelled" }));
  assert.equal(problems.length, 1);
  assert.match(problems[0], /changes cancelled/);
});

test("changes failed fails", () => {
  assert.match(gateProblems(needs({ changes: "failure" }))[0], /changes failure/);
});

test("changes skipped fails", () => {
  assert.match(gateProblems(needs({ changes: "skipped" }))[0], /changes skipped/);
});

test("a cancelled lane fails", () => {
  const context = needs({
    outputs: rustPlanned,
    results: { "rust-lint": "success", "rust-test": "cancelled" },
  });
  assert.deepEqual(gateProblems(context), ["rust-test cancelled"]);
});

test("a failed lane fails", () => {
  const context = needs({ outputs: { tools: "true" }, results: { tools: "failure" } });
  assert.deepEqual(gateProblems(context), ["tools failure"]);
});

test("a lane the plan asked for but that was skipped fails", () => {
  const context = needs({ outputs: rustPlanned, results: { "rust-lint": "success" } });
  assert.deepEqual(gateProblems(context), ["rust-test was planned but skipped"]);
});

test("a lane skipped because its paths did not change is legitimate", () => {
  // Only desktop changed: ui, tools, screens and every Rust lane are skipped by the plan.
  const context = needs({ outputs: { desktop: "true" }, results: { desktop: "success" } });
  assert.deepEqual(gateProblems(context), []);
});

test("an empty visual plan skips ui-visual legitimately, a missing one does not", () => {
  const base = { ui: "true" };
  assert.deepEqual(
    gateProblems(needs({ outputs: { ...base, visual_shards: "[]" }, results: { ui: "success" } })),
    [],
  );
  const missing = gateProblems(needs({ outputs: base, results: { ui: "success" } }));
  assert.match(missing.join("\n"), /no visual plan/);
  const ran = gateProblems(
    needs({
      outputs: { ...base, visual_shards: "[1,2]" },
      results: { ui: "success", "ui-visual": "success" },
    }),
  );
  assert.deepEqual(ran, []);
  const notRun = gateProblems(needs({ outputs: { ...base, visual_shards: "[1]" }, results: { ui: "success" } }));
  assert.deepEqual(notRun, ["ui-visual was planned but skipped"]);
});

test("Rust paths changed but no Rust plan fails", () => {
  const problems = gateProblems(needs({ outputs: { rust_changed: "true" } }));
  assert.match(problems.join("\n"), /no Rust plan/);
});

test("a needed job missing from the context fails", () => {
  const context = needs();
  delete context.screens;
  assert.deepEqual(gateProblems(context), ["job screens is missing from the needs context"]);
  assert.deepEqual(gateProblems(null), ["the needs context is missing"]);
});

test("the script exits 1 for a cancelled changes job and 0 for a clean plan", () => {
  const run = (context) =>
    spawnSync(process.execPath, [script], {
      env: { ...process.env, NEEDS_JSON: JSON.stringify(context) },
      encoding: "utf8",
    });
  const cancelled = run(needs({ changes: "cancelled" }));
  assert.equal(cancelled.status, 1);
  assert.match(cancelled.stderr, /changes cancelled/);
  assert.equal(run(needs()).status, 0);
  const garbage = spawnSync(process.execPath, [script], {
    env: { ...process.env, NEEDS_JSON: "not json" },
    encoding: "utf8",
  });
  assert.equal(garbage.status, 1);
});

test("the agents lane: planned and green passes, planned but cancelled, failed or skipped does not", () => {
  const outputs = { agents: "true" };
  assert.deepEqual(gateProblems(needs({ outputs, results: { agents: "success" } })), []);
  assert.deepEqual(gateProblems(needs({ outputs, results: { agents: "cancelled" } })), ["agents cancelled"]);
  assert.deepEqual(gateProblems(needs({ outputs, results: { agents: "failure" } })), ["agents failure"]);
  assert.deepEqual(gateProblems(needs({ outputs })), ["agents was planned but skipped"]);
  // No agents file changed: skipping the lane is legitimate.
  assert.deepEqual(gateProblems(needs()), []);
});

test("the deploy-guard lane: planned and green passes, cancelled or skipped when planned fails", () => {
  const outputs = { deploy: "true" };
  assert.deepEqual(gateProblems(needs({ outputs, results: { "deploy-guard": "success" } })), []);
  assert.deepEqual(gateProblems(needs({ outputs, results: { "deploy-guard": "cancelled" } })), ["deploy-guard cancelled"]);
  assert.deepEqual(gateProblems(needs({ outputs })), ["deploy-guard was planned but skipped"]);
});
