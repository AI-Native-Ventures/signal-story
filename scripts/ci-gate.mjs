// The decision of the required `ci` job in .github/workflows/ci.yml, as code so that it can be tested.
//
// The job receives `toJSON(needs)`: for every job it needs, its `result` and (for `changes`) its `outputs`. It fails
// unless every lane that the change plan asked for succeeded. A lane may be skipped only because `changes` said its
// paths did not change. In particular a `changes` job that was cancelled, failed or never ran (for example the hosted
// runner was never acquired) leaves every lane skipped, and that must not pass.
//
//   NEEDS_JSON='<toJSON(needs)>' GITHUB_TOKEN=... node scripts/ci-gate.mjs   (add --needs-only to skip the API check)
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
  portals: (o) => o.portals === "true",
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

/**
 * The second check, on the run's own jobs from the GitHub API. A matrix job's `needs` result is one value for all of its
 * shards and hides a cancelled one: PR 77 showed `ci` green with 2 of 4 `ui-visual` shards cancelled (the macOS runner
 * was never acquired). Every job except the gate itself must have finished with `success` or `skipped`.
 * @param {Array<{name: string, status: string, conclusion: string | null}>} jobs the run's latest jobs
 * @param {string} [gateName] the name of the gate job, which is still running when it reads this
 * @returns {string[]} the reasons the gate must fail
 */
export function jobsProblems(jobs, gateName = "ci") {
  if (!Array.isArray(jobs) || jobs.length === 0) return ["the run's job list is empty or missing"];
  const problems = [];
  for (const job of jobs) {
    if (job.name === gateName) continue;
    if (job.status !== "completed") {
      problems.push(`job ${job.name} has not finished (${job.status})`);
    } else if (job.conclusion !== "success" && job.conclusion !== "skipped") {
      problems.push(`job ${job.name} ${job.conclusion}`);
    }
  }
  return problems;
}

/**
 * Every job of the run, newest execution of each (`filter=latest`, so a re-run shard replaces its cancelled one).
 * Throws on any API failure: the gate fails closed.
 */
export async function fetchRunJobs({ apiUrl, repo, runId, token, fetchImpl = fetch }) {
  const jobs = [];
  for (let page = 1; page <= 20; page += 1) {
    const url = `${apiUrl}/repos/${repo}/actions/runs/${runId}/jobs?filter=latest&per_page=100&page=${page}`;
    const response = await fetchImpl(url, {
      headers: {
        Accept: "application/vnd.github+json",
        Authorization: `Bearer ${token}`,
        "X-GitHub-Api-Version": "2022-11-28",
      },
    });
    if (!response.ok) throw new Error(`GET ${url} answered ${response.status}`);
    const body = await response.json();
    if (!Array.isArray(body.jobs)) throw new Error("the jobs answer has no jobs list");
    jobs.push(...body.jobs);
    if (jobs.length >= body.total_count || body.jobs.length === 0) return jobs;
  }
  throw new Error("more than 2000 jobs: refusing to guess");
}

async function main() {
  let needs;
  try {
    needs = JSON.parse(process.env.NEEDS_JSON ?? "");
  } catch {
    console.error("::error::NEEDS_JSON is not valid JSON");
    process.exit(1);
  }
  const problems = gateProblems(needs);

  // The API check is on unless `--needs-only` is passed (local use). In Actions it needs `actions: read`.
  if (!process.argv.includes("--needs-only")) {
    const { GITHUB_API_URL: apiUrl, GITHUB_REPOSITORY: repo, GITHUB_RUN_ID: runId, GITHUB_TOKEN: token } = process.env;
    if (!apiUrl || !repo || !runId || !token) {
      problems.push("GITHUB_API_URL, GITHUB_REPOSITORY, GITHUB_RUN_ID and GITHUB_TOKEN are required to read the run's jobs");
    } else {
      try {
        const jobs = await fetchRunJobs({ apiUrl, repo, runId, token });
        problems.push(...jobsProblems(jobs, process.env.CI_GATE_JOB_NAME || "ci"));
      } catch (error) {
        problems.push(`could not read the run's jobs, so no matrix shard was checked: ${error.message}`);
      }
    }
  }

  for (const problem of problems) console.error(`::error::${problem}`);
  if (problems.length > 0) process.exit(1);
  console.log("ok: every planned lane succeeded, every job of the run finished success or skipped");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main();
