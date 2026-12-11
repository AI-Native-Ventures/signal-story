import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { fetchRunJobs, gateProblems, jobsProblems, NEEDED_JOBS } from "./ci-gate.mjs";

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

test("the portals lane: planned and green passes, planned but skipped or failed fails, unplanned skip is fine", () => {
  assert.deepEqual(gateProblems(needs({ outputs: { portals: "true" }, results: { portals: "success" } })), []);
  assert.deepEqual(gateProblems(needs({ outputs: { portals: "true" } })), ["portals was planned but skipped"]);
  assert.deepEqual(gateProblems(needs({ outputs: { portals: "true" }, results: { portals: "failure" } })), [
    "portals failure",
  ]);
  assert.deepEqual(gateProblems(needs({ outputs: { desktop: "true" }, results: { desktop: "success" } })), []);
  assert.ok(NEEDED_JOBS.includes("portals"));
});

test("a needed job missing from the context fails", () => {
  const context = needs();
  delete context.screens;
  assert.deepEqual(gateProblems(context), ["job screens is missing from the needs context"]);
  assert.deepEqual(gateProblems(null), ["the needs context is missing"]);
});

test("the script exits 1 for a cancelled changes job and 0 for a clean plan", () => {
  const run = (context) =>
    spawnSync(process.execPath, [script, "--needs-only"], {
      env: { ...process.env, NEEDS_JSON: JSON.stringify(context) },
      encoding: "utf8",
    });
  const cancelled = run(needs({ changes: "cancelled" }));
  assert.equal(cancelled.status, 1);
  assert.match(cancelled.stderr, /changes cancelled/);
  assert.equal(run(needs()).status, 0);
  const garbage = spawnSync(process.execPath, [script, "--needs-only"], {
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

// The jobs of the run, from the GitHub API. `needs` has one result per matrix job and hides a cancelled shard.

// Recorded from the API: GET /repos/{repo}/actions/runs/48309165313/attempts/1/jobs, the run of PR 77 where the `ci`
// gate went green with ui-visual shards 1 and 3 cancelled (runner never acquired) and 2 and 4 successful.
const recorded = JSON.parse(readFileSync(path.join(path.dirname(script), "fixtures/ci-gate/run-48309165313-attempt-1-jobs.json"), "utf8"));
const named = (jobs, name) => jobs.find((job) => job.name === name);
// What the gate sees while it runs: the same jobs, the gate itself still in progress.
const atGateTime = () =>
  recorded.jobs.map((job) => (job.name === "ci" ? { ...job, status: "in_progress", conclusion: null, completed_at: null } : { ...job }));
const withConclusion = (jobs, name, conclusion, status = "completed") =>
  jobs.map((job) => (job.name === name ? { ...job, conclusion, status } : job));

test("the recorded PR 77 run has the shape that fooled the gate: 2 shards success, 2 cancelled", () => {
  const shards = recorded.jobs.filter((job) => job.name.startsWith("ui-visual"));
  assert.deepEqual(shards.map((job) => job.conclusion).sort(), ["cancelled", "cancelled", "success", "success"]);
  assert.equal(named(recorded.jobs, "ci").conclusion, "success");
});

test("the PR 77 jobs fail the gate: both cancelled shards are named", () => {
  assert.deepEqual(jobsProblems(atGateTime()), ["job ui-visual (1/4) cancelled", "job ui-visual (3/4) cancelled"]);
  // Reading the recorded run afterwards, with the gate completed, gives the same answer: the gate is skipped by name.
  assert.deepEqual(jobsProblems(recorded.jobs), ["job ui-visual (1/4) cancelled", "job ui-visual (3/4) cancelled"]);
});

test("the same run with every shard re-run to success passes", () => {
  let jobs = atGateTime();
  jobs = withConclusion(jobs, "ui-visual (1/4)", "success");
  jobs = withConclusion(jobs, "ui-visual (3/4)", "success");
  assert.deepEqual(jobsProblems(jobs), []);
});

test("a failed job, a job still queued or running, and a missing job list all fail", () => {
  assert.deepEqual(jobsProblems(withConclusion(withConclusion(withConclusion(atGateTime(), "ui-visual (1/4)", "success"), "ui-visual (3/4)", "success"), "ui", "failure")), ["job ui failure"]);
  const queued = withConclusion(withConclusion(atGateTime(), "ui-visual (1/4)", null, "queued"), "ui-visual (3/4)", "success");
  assert.deepEqual(jobsProblems(queued), ["job ui-visual (1/4) has not finished (queued)"]);
  assert.deepEqual(jobsProblems([]), ["the run's job list is empty or missing"]);
  assert.deepEqual(jobsProblems(undefined), ["the run's job list is empty or missing"]);
});

test("skipped jobs are fine and the gate's own name is the only exemption", () => {
  assert.equal(named(recorded.jobs, "tools").conclusion, "skipped");
  const jobs = [
    { name: "changes", status: "completed", conclusion: "success" },
    { name: "tools", status: "completed", conclusion: "skipped" },
    { name: "ci", status: "in_progress", conclusion: null },
  ];
  assert.deepEqual(jobsProblems(jobs), []);
  assert.deepEqual(jobsProblems(jobs, "gate"), ["job ci has not finished (in_progress)"]);
});

test("fetchRunJobs reads every page of the latest jobs and fails closed on an API error", async () => {
  const urls = [];
  const page = (jobs, total) => ({ ok: true, status: 200, json: async () => ({ total_count: total, jobs }) });
  const answers = [page(recorded.jobs.slice(0, 4), 9), page(recorded.jobs.slice(4, 8), 9), page(recorded.jobs.slice(8), 9)];
  const fetchImpl = async (url, options) => {
    urls.push(url);
    assert.equal(options.headers.Authorization, "Bearer t0ken");
    return answers.shift();
  };
  const jobs = await fetchRunJobs({ apiUrl: "https://api.example", repo: "o/r", runId: "7", token: "t0ken", fetchImpl });
  assert.equal(jobs.length, 9);
  assert.match(urls[0], /\/repos\/o\/r\/actions\/runs\/7\/jobs\?filter=latest&per_page=100&page=1$/);
  assert.equal(urls.length, 3);
  const denied = async () => ({ ok: false, status: 403, json: async () => ({}) });
  await assert.rejects(fetchRunJobs({ apiUrl: "https://api.example", repo: "o/r", runId: "7", token: "x", fetchImpl: denied }), /403/);
  const odd = async () => ({ ok: true, status: 200, json: async () => ({ message: "nope" }) });
  await assert.rejects(fetchRunJobs({ apiUrl: "https://api.example", repo: "o/r", runId: "7", token: "x", fetchImpl: odd }), /no jobs list/);
});

/** Runs the real script against a local server that plays the GitHub API. */
async function runWithApi(respond, extraEnv = {}) {
  const server = createServer((request, response) => {
    const [status, body] = respond(request);
    response.writeHead(status, { "content-type": "application/json" });
    response.end(JSON.stringify(body));
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const env = {
    ...process.env,
    NEEDS_JSON: JSON.stringify(needs()),
    GITHUB_API_URL: `http://127.0.0.1:${server.address().port}`,
    GITHUB_REPOSITORY: "o/r",
    GITHUB_RUN_ID: "48309165313",
    GITHUB_TOKEN: "t0ken",
    ...extraEnv,
  };
  try {
    return await new Promise((resolve) => {
      const child = spawn(process.execPath, [script], { env });
      let stderr = "";
      let stdout = "";
      child.stderr.on("data", (chunk) => (stderr += chunk));
      child.stdout.on("data", (chunk) => (stdout += chunk));
      child.on("close", (status) => resolve({ status, stderr, stdout }));
    });
  } finally {
    server.close();
  }
}

test("the gate script fails on the PR 77 jobs, passes when they are green, fails closed on API errors", async () => {
  const jobsAnswer = (jobs) => () => [200, { total_count: jobs.length, jobs }];
  const bad = await runWithApi(jobsAnswer(atGateTime()));
  assert.equal(bad.status, 1);
  assert.match(bad.stderr, /job ui-visual \(1\/4\) cancelled/);
  assert.match(bad.stderr, /job ui-visual \(3\/4\) cancelled/);

  let green = withConclusion(atGateTime(), "ui-visual (1/4)", "success");
  green = withConclusion(green, "ui-visual (3/4)", "success");
  const good = await runWithApi(jobsAnswer(green));
  assert.equal(good.status, 0, good.stderr);

  const seen = [];
  await runWithApi((request) => {
    seen.push([request.url, request.headers.authorization]);
    return [200, { total_count: green.length, jobs: green }];
  });
  assert.match(seen[0][0], /^\/repos\/o\/r\/actions\/runs\/48309165313\/jobs\?filter=latest/);
  assert.equal(seen[0][1], "Bearer t0ken");

  const denied = await runWithApi(() => [403, { message: "Resource not accessible by integration" }]);
  assert.equal(denied.status, 1);
  assert.match(denied.stderr, /could not read the run's jobs/);

  const noToken = await runWithApi(jobsAnswer(green), { GITHUB_TOKEN: "" });
  assert.equal(noToken.status, 1);
  assert.match(noToken.stderr, /GITHUB_TOKEN are required/);

  // A planned lane that the needs context says failed still fails when the jobs list is clean.
  const needsBad = await runWithApi(jobsAnswer(green), { NEEDS_JSON: JSON.stringify(needs({ changes: "cancelled" })) });
  assert.equal(needsBad.status, 1);
  assert.match(needsBad.stderr, /changes cancelled/);
});
