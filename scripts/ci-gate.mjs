// The decision of the required `ci` job in .github/workflows/ci.yml, as code so that it can be tested.
//
// The job receives `toJSON(needs)`: for every job it needs, its `result` and (for `changes`) its `outputs`. It fails
// unless every lane that the change plan asked for succeeded. A lane may be skipped only because `changes` said its
// paths did not change. In particular a `changes` job that was cancelled, failed or never ran (for example the hosted
// runner was never acquired) leaves every lane skipped, and that must not pass.
//
//   NEEDS_JSON='<toJSON(needs)>' node scripts/ci-gate.mjs
import { pathToFileURL } from "node:url";

/** Every job the gate waits for, and when the plan says it must run. `o` is `needs.changes.outputs`. */
const LANES = {
  ui: (o) => o.ui === "true",
  // `ui-visual` runs when ui files changed and the plan names at least one shard ("[]" means no story is affected).
  "ui-visual": (o) => o.ui === "true" && o.visual_shards !== "" && o.visual_shards !== "[]",
  tools: (o) => o.tools === "true",
  "deploy-guard": (o) => o.deploy === "true",
  agents: (o) => o.agents === "true",
  screens: (o) => o.screens === "true",
  "rust-lint": (o) => o.rust === "true",
  "rust-test": (o) => o.rust === "true",
  "postgres-test": (o) => o.postgres === "true",
  desktop: (o) => o.desktop === "true",
};

export const NEEDED_JOBS = ["changes", ...Object.keys(LANES)];

/**
 * @param {Record<string, {result?: string, outputs?: Record<string, string>}>} needs `toJSON(needs)`
 * @returns {string[]} the reasons the gate must fail, empty when it may pass
 */
export function gateProblems(needs) {
  const problems = [];
  if (needs === null || typeof needs !== "object") return ["the needs context is missing"];

  for (const name of NEEDED_JOBS) {
    if (!needs[name] || typeof needs[name].result !== "string") {
      problems.push(`job ${name} is missing from the needs context`);
    }
  }
  if (problems.length > 0) return problems;

  const changes = needs.changes;
  if (changes.result !== "success") {
    // Cancelled covers a runner that was never acquired. Everything else is skipped behind it, so stop here.
    return [`changes ${changes.result}: no lane was planned, so none of the tests ran`];
  }
  const outputs = changes.outputs ?? {};

  // The plan steps write their output or fail. A missing answer means the planner did not run.
  if (outputs.ui === "true" && !outputs.visual_shards) {
    problems.push("ui files changed but the changes job produced no visual plan: visual tests did not run");
  }
  if (outputs.rust_changed === "true" && !outputs.rust) {
    problems.push("Rust files changed but the changes job produced no Rust plan: Rust checks did not run");
  }

  for (const [name, wanted] of Object.entries(LANES)) {
    const result = needs[name].result;
    if (result === "failure" || result === "cancelled") {
      problems.push(`${name} ${result}`);
    } else if (wanted(outputs) && result !== "success") {
      problems.push(`${name} was planned but ${result}`);
    } else if (result !== "success" && result !== "skipped") {
      problems.push(`${name} has the unexpected result ${result}`);
    }
  }
  return problems;
}

function main() {
  let needs;
  try {
    needs = JSON.parse(process.env.NEEDS_JSON ?? "");
  } catch {
    console.error("::error::NEEDS_JSON is not valid JSON");
    process.exit(1);
  }
  const problems = gateProblems(needs);
  for (const problem of problems) console.error(`::error::${problem}`);
  if (problems.length > 0) process.exit(1);
  console.log("ok: every planned lane succeeded, and the others were skipped by the plan");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
