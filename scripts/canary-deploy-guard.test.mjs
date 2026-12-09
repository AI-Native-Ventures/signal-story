// Proves the canary deploy can only ever target the canary app, from develop. Two layers: the guard function
// the workflow runs before it touches Fly, and structural checks on the workflow and Fly config text.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { CANARY_APP, CANARY_CONFIG, CANARY_REF, checkCanaryTarget } from "./canary-deploy-guard.mjs";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (rel) => readFileSync(path.join(repoRoot, rel), "utf8");
const workflow = read(".github/workflows/deploy-canary.yml");
const toml = read(CANARY_CONFIG);

const good = { ref: CANARY_REF, app: CANARY_APP, config: CANARY_CONFIG, toml };

test("the real canary target passes the guard", () => {
  assert.deepEqual(checkCanaryTarget(good), []);
});

test("refuses every ref except develop", () => {
  for (const ref of ["refs/heads/main", "refs/heads/production", "refs/heads/feature/x", "refs/tags/v1", "", undefined]) {
    assert.notDeepEqual(checkCanaryTarget({ ...good, ref }), [], `ref ${ref} must be refused`);
  }
});

test("refuses every app except the canary app", () => {
  const apps = [
    "signal-story-relay",
    "signal-story-relay-prod",
    "signal-story-relay-production",
    "colony-relay",
    "colony-relay-canary",
    "signal-story-relay-canary-2",
    "",
    undefined,
  ];
  for (const app of apps) {
    assert.notDeepEqual(checkCanaryTarget({ ...good, app }), [], `app ${app} must be refused`);
  }
});

test("refuses any config file except the canary one", () => {
  for (const config of ["deploy/fly/fly.prod.toml", "deploy/fly/fly.toml", "fly.toml", "", undefined]) {
    assert.notDeepEqual(checkCanaryTarget({ ...good, config }), [], `config ${config} must be refused`);
  }
});

test("refuses a Fly config that names another app or is not canary", () => {
  const otherApp = toml.replace('app = "signal-story-relay-canary"', 'app = "signal-story-relay"');
  const otherEnv = toml.replace('SS_ENV = "canary"', 'SS_ENV = "prod"');
  assert.notDeepEqual(checkCanaryTarget({ ...good, toml: otherApp }), []);
  assert.notDeepEqual(checkCanaryTarget({ ...good, toml: otherEnv }), []);
  assert.notDeepEqual(checkCanaryTarget({ ...good, toml: `${toml}\n# prod\n` }), []);
});

test("the Fly config really is the canary app", () => {
  assert.match(toml, /^app = "signal-story-relay-canary"$/m);
  assert.match(toml, /^SS_ENV = "canary"$/m);
  assert.doesNotMatch(toml, /prod/i);
});

test("the workflow triggers only on develop pushes and manual runs", () => {
  const on = workflow.slice(workflow.indexOf("\non:"), workflow.indexOf("\nconcurrency:"));
  assert.match(on, /branches: \[develop\]/);
  assert.match(on, /workflow_dispatch:/);
  assert.doesNotMatch(on, /pull_request|schedule|tags:|release:|main|prod/i);
});

test("the workflow job is gated to develop, uses the canary environment and runs the guard before flyctl", () => {
  assert.match(workflow, /if: github\.ref == 'refs\/heads\/develop'/);
  assert.match(workflow, /^\s+environment: canary$/m);
  const guard = workflow.indexOf("canary-deploy-guard.mjs");
  const deploy = workflow.indexOf("flyctl deploy");
  assert.ok(guard > 0 && deploy > guard, "the guard step must come before flyctl deploy");
  assert.match(workflow, /FLY_APP: signal-story-relay-canary/);
  assert.match(workflow, /--app "\$FLY_APP"/);
  assert.match(workflow, /--config "\$FLY_CONFIG"/);
});

test("the workflow polls the public /_readiness path, and Fly's own check uses it too", () => {
  assert.match(workflow, /^\s+READY_PATH: \/_readiness$/m);
  assert.match(workflow, /url="\$\{CANARY_BASE_URL\}\$\{READY_PATH\}"/);
  assert.match(workflow, /CANARY_BASE_URL: https:\/\/api\.canary\.signalstory\.co\.za$/m);
  assert.doesNotMatch(workflow, /readyz/);
  assert.match(toml, /^path = "\/_readiness"$/m);
  assert.match(toml, /^primary_region = "iad"$/m);
  assert.match(toml, /PLACEHOLDER: set to the database region during owner setup/);
});

test("the workflow never mentions production or main", () => {
  assert.doesNotMatch(workflow, /\bprod(uction)?\b/i);
  assert.doesNotMatch(workflow, /refs\/heads\/main|branches: \[[^\]]*main/);
});

test("the workflow runs on macOS or Windows only, never Linux", () => {
  const runners = [...workflow.matchAll(/^\s+runs-on:\s*(\S+)/gm)].map((m) => m[1]);
  assert.ok(runners.length > 0);
  for (const r of runners) assert.match(r, /^(macos-latest|windows-latest)$/);
  assert.doesNotMatch(workflow, /ubuntu|linux/i);
});

test("the only secret the workflow reads is the canary Fly deploy token", () => {
  const names = [...workflow.matchAll(/secrets\.([A-Za-z0-9_]+)/g)].map((m) => m[1]);
  assert.ok(names.length > 0);
  for (const n of names) assert.equal(n, "FLY_API_TOKEN");
});

test("no em-dashes in the deploy files", () => {
  for (const text of [workflow, toml, read("scripts/canary-deploy-guard.mjs")]) {
    assert.ok(!text.includes("—"));
  }
});
