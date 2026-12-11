// Proves the canary deploy can only ever target the canary app, from develop. Two layers: the guard function
// the workflow runs before it touches Fly, and structural checks on the workflow and Fly config text.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { CANARY_APP, CANARY_CONFIG, CANARY_REF, checkCanaryTarget } from "./canary-deploy-guard.mjs";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (rel) => readFileSync(path.join(repoRoot, rel), "utf8");
const workflow = read(".github/workflows/deploy-canary.yml");
const toml = read(CANARY_CONFIG);

const cliPath = path.join(repoRoot, "scripts/canary-deploy-guard-cli.mjs");
const scratch = mkdtempSync(path.join(tmpdir(), "canary-guard-"));
after(() => rmSync(scratch, { recursive: true, force: true }));

const goodEnv = { GITHUB_REF: CANARY_REF, FLY_APP: CANARY_APP, FLY_CONFIG: CANARY_CONFIG };
// Runs the real command line from the repository root with exactly this environment.
function runCli(env, { script = cliPath, args = [] } = {}) {
  return spawnSync(process.execPath, [script, ...args], {
    cwd: repoRoot,
    env: { PATH: process.env.PATH, ...env },
    encoding: "utf8",
  });
}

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
  const guard = workflow.indexOf("canary-deploy-guard-cli.mjs");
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
  assert.match(toml, /^primary_region = "ams"$/m);
  assert.match(toml, /signal-story-pg-canary\) and Redis app \(signal-story-redis-canary\) run in ams too/);
});

test("the workflow never mentions production or main", () => {
  assert.doesNotMatch(workflow, /\bprod(uction)?\b/i);
  assert.doesNotMatch(workflow, /refs\/heads\/main|branches: \[[^\]]*main/);
});

test("flyctl is one pinned release whose checksum is checked before use", () => {
  assert.ok(!/^\s*-?\s*uses:\s*superfly\/flyctl-actions/m.test(workflow), "the setup-flyctl action failed on the Windows runner");
  assert.match(workflow, /FLYCTL_VERSION: "\d+\.\d+\.\d+"/);
  assert.match(workflow, /FLYCTL_SHA256: "[0-9a-f]{64}"/);
  const install = workflow.indexOf("Get-FileHash");
  const unpack = workflow.indexOf("Expand-Archive");
  const deploy = workflow.indexOf("flyctl deploy");
  assert.ok(install > 0 && unpack > install && deploy > unpack, "hash check, then unpack, then deploy");
});

test("the deploy runs on Windows, in bash, so it does not wait behind the macOS CI queue", () => {
  const job = workflow.slice(workflow.indexOf("\n  deploy:"));
  assert.match(job, /^\s+runs-on:\s*windows-latest\s*$/m);
  assert.match(job, /defaults:\s*\n\s+run:\s*\n\s+shell:\s*bash/);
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
  const files = ["scripts/canary-deploy-guard.mjs", "scripts/canary-deploy-guard-cli.mjs", "scripts/fly-entrypoint.sh"];
  for (const text of [workflow, toml, ...files.map(read)]) {
    assert.ok(!text.includes("—"));
  }
});

// Fail closed: the command line the workflow runs.

test("the command line passes for the canary on develop", () => {
  const r = runCli(goodEnv);
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /canary deploy target ok/);
});

test("the command line exits 1 for main, another app, another config, with the reasons", () => {
  const cases = [
    { ...goodEnv, GITHUB_REF: "refs/heads/main" },
    { ...goodEnv, FLY_APP: "signal-story-relay" },
    { ...goodEnv, FLY_CONFIG: "deploy/fly/fly.prod.toml" },
  ];
  for (const env of cases) {
    const r = runCli(env);
    assert.equal(r.status, 1, JSON.stringify(env));
    assert.match(r.stderr, /canary deploy refused/);
  }
});

test("the command line exits 1 when run through a symlinked path (no silent pass)", () => {
  const dir = path.join(scratch, "linked");
  mkdirSync(dir);
  const link = path.join(dir, "guard.mjs");
  symlinkSync(cliPath, link);
  const bad = runCli({ ...goodEnv, GITHUB_REF: "refs/heads/main" }, { script: link });
  assert.equal(bad.status, 1, "a symlinked invocation must still check, and refuse main");
  assert.match(bad.stderr, /canary deploy refused/);
  const ok = runCli(goodEnv, { script: link });
  assert.equal(ok.status, 0, ok.stderr);
});

test("the command line exits 1 for missing values, unknown arguments and an unreadable config", () => {
  for (const missing of ["GITHUB_REF", "FLY_APP", "FLY_CONFIG"]) {
    const env = { ...goodEnv };
    delete env[missing];
    const r = runCli(env);
    assert.equal(r.status, 1, `${missing} missing`);
    assert.match(r.stderr, /missing environment/);
  }
  assert.equal(runCli({ ...goodEnv, GITHUB_REF: "" }).status, 1);
  const extra = runCli(goodEnv, { args: ["--force"] });
  assert.equal(extra.status, 1);
  assert.match(extra.stderr, /unexpected arguments/);
  const noFile = runCli({ ...goodEnv, FLY_CONFIG: "deploy/fly/does-not-exist.toml" });
  assert.equal(noFile.status, 1);
  assert.match(noFile.stderr, /cannot read the Fly config/);
});

// The relay is never open, and never migrates as the app role.

test("the guard fails when the relay would start open", () => {
  for (const key of ["BUZZ_REQUIRE_AUTH_TOKEN", "BUZZ_REQUIRE_RELAY_MEMBERSHIP"]) {
    assert.match(toml, new RegExp(`^${key} = "true"$`, "m"), `${key} is set to true in the canary config`);
    const missing = toml.replace(new RegExp(`^${key} = "true"\\n`, "m"), "");
    assert.notEqual(missing, toml);
    assert.ok(checkCanaryTarget({ ...good, toml: missing }).some((p) => p.includes(key)), `${key} missing is refused`);
    for (const value of ["false", "0", "", "TRUE", "yes"]) {
      const wrong = toml.replace(`${key} = "true"`, `${key} = "${value}"`);
      assert.ok(checkCanaryTarget({ ...good, toml: wrong }).some((p) => p.includes(key)), `${key}=${value} is refused`);
    }
  }
});

test("the guard fails when the canary could reach a live PayFast merchant or builds links from another origin", () => {
  assert.match(toml, /^COLONY_PAYMENTS_SANDBOX = "true"$/m);
  assert.match(toml, /^SS_PUBLIC_ORIGIN = "https:\/\/api\.canary\.signalstory\.co\.za"$/m);
  const missing = toml.replace(/^COLONY_PAYMENTS_SANDBOX = "true"\n/m, "");
  assert.notEqual(missing, toml);
  assert.ok(checkCanaryTarget({ ...good, toml: missing }).some((p) => p.includes("COLONY_PAYMENTS_SANDBOX")));
  for (const value of ["false", "0", "", "TRUE"]) {
    const wrong = toml.replace('COLONY_PAYMENTS_SANDBOX = "true"', `COLONY_PAYMENTS_SANDBOX = "${value}"`);
    assert.ok(checkCanaryTarget({ ...good, toml: wrong }).some((p) => p.includes("COLONY_PAYMENTS_SANDBOX")), `sandbox=${value} is refused`);
  }
  const noOrigin = toml.replace(/^SS_PUBLIC_ORIGIN = .*\n/m, "");
  assert.ok(checkCanaryTarget({ ...good, toml: noOrigin }).some((p) => p.includes("SS_PUBLIC_ORIGIN")));
  const other = toml.replace(/^(SS_PUBLIC_ORIGIN = ").*"$/m, '$1https://api.example.test"');
  assert.ok(checkCanaryTarget({ ...good, toml: other }).some((p) => p.includes("SS_PUBLIC_ORIGIN")));
});

test("migrations are a release command run as the owner role, never at relay start", () => {
  assert.doesNotMatch(toml, /^\s*BUZZ_AUTO_MIGRATE\s*=/m);
  assert.ok(checkCanaryTarget({ ...good, toml: `${toml}\nBUZZ_AUTO_MIGRATE = "true"\n` }).some((p) => p.includes("BUZZ_AUTO_MIGRATE")));
  const release = /^release_command = "(.*)"$/m.exec(toml);
  assert.ok(release, "release_command is set");
  assert.match(release[1], /buzz-admin migrate/);
  const noRelease = toml.replace(/^release_command = .*\n/m, "");
  assert.ok(checkCanaryTarget({ ...good, toml: noRelease }).some((p) => p.includes("release_command")));
  const appRole = toml.replaceAll("SS_MIGRATION_DATABASE_URL", "DATABASE_URL");
  assert.ok(checkCanaryTarget({ ...good, toml: appRole }).some((p) => p.includes("release_command")));
});

// These three run the image's Linux entrypoint (a /bin/sh script) as a process. The deploy job runs on a Windows
// runner, which cannot exec a shell script directly; the ci workflow runs this whole file on macOS before every merge,
// so the entrypoint stays covered. On Windows they are skipped, never weakened.
const ENTRYPOINT_SKIP = process.platform === "win32" && "runs the Linux image entrypoint; covered by ci on macOS";

// Run the real release command text with a stub in place of buzz-admin: it must hand the OWNER url to the
// migrate process as DATABASE_URL, and must not run at all without it.
function runRelease(env) {
  const release = /^release_command = "(.*)"$/m.exec(toml)[1].replace(/\\"/g, '"');
  const bin = path.join(scratch, "bin");
  mkdirSync(bin, { recursive: true });
  const stub = path.join(bin, "buzz-admin");
  writeFileSync(stub, '#!/bin/sh\necho "ARGS=$* DATABASE_URL=$DATABASE_URL"\n');
  chmodSync(stub, 0o755);
  const script = release.replace("/usr/local/bin/buzz-admin", stub);
  // Same path Fly takes: the entrypoint runs the release command when RELEASE_COMMAND=1.
  const m = /^sh -c '(.*)'$/s.exec(script);
  assert.ok(m, "release_command is sh -c '...'");
  return spawnSync(path.join(repoRoot, "scripts/fly-entrypoint.sh"), ["sh", "-c", m[1]], {
    env: { PATH: process.env.PATH, RELEASE_COMMAND: "1", ...env },
    encoding: "utf8",
  });
}

test("the release command migrates with the owner url as DATABASE_URL, for that process only", { skip: ENTRYPOINT_SKIP }, () => {
  const r = runRelease({ DATABASE_URL: "postgres://app-role", SS_MIGRATION_DATABASE_URL: "postgres://owner-role" });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout.trim(), "ARGS=migrate DATABASE_URL=postgres://owner-role");
});

test("the release command refuses to run without the owner url (it never falls back to the app role)", { skip: ENTRYPOINT_SKIP }, () => {
  for (const env of [{ DATABASE_URL: "postgres://app-role" }, { DATABASE_URL: "postgres://app-role", SS_MIGRATION_DATABASE_URL: "" }]) {
    const r = runRelease(env);
    assert.notEqual(r.status, 0);
    assert.equal(r.stdout, "");
    assert.match(r.stderr, /SS_MIGRATION_DATABASE_URL is not set/);
  }
});

test("the entrypoint refuses an empty release command", { skip: ENTRYPOINT_SKIP }, () => {
  const r = spawnSync(path.join(repoRoot, "scripts/fly-entrypoint.sh"), [], {
    env: { PATH: process.env.PATH, RELEASE_COMMAND: "1" },
    encoding: "utf8",
  });
  assert.equal(r.status, 64);
});

test("CI and the deploy workflow both run these tests", () => {
  const ci = read(".github/workflows/ci.yml");
  // The entrypoint tests are skipped on Windows, so the ci job that runs this file must be a macOS job.
  const ciJob = ci.slice(0, ci.indexOf("node --test scripts/canary-deploy-guard.test.mjs"));
  const lastRunner = [...ciJob.matchAll(/^\s+runs-on:\s*(\S+)/gm)].at(-1)?.[1];
  assert.equal(lastRunner, "macos-latest", "the ci job that runs the guard tests must run on macOS");
  assert.match(ci, /node --test .*scripts\/canary-deploy-guard\.test\.mjs/);
  assert.match(ci, /'scripts\/canary-deploy-guard\*'/);
  const tests = workflow.indexOf("node --test scripts/canary-deploy-guard.test.mjs");
  const guard = workflow.indexOf("canary-deploy-guard-cli.mjs");
  assert.ok(tests > 0 && guard > tests, "the guard tests run before the guard step");
});

test("the workflow does not leave checkout credentials in the workspace", () => {
  assert.match(workflow, /persist-credentials: false/);
});

// Fix round 2.

test("running the library directly never passes: it exits 1, also through a symlink", () => {
  const lib = path.join(repoRoot, "scripts/canary-deploy-guard.mjs");
  const direct = runCli(goodEnv, { script: lib });
  assert.equal(direct.status, 1, "good values must not make a direct run pass either");
  assert.match(direct.stderr, /canary-deploy-guard-cli\.mjs/);
  const bad = runCli({ ...goodEnv, GITHUB_REF: "refs/heads/main" }, { script: lib });
  assert.equal(bad.status, 1);
  const dir = path.join(scratch, "linked-lib");
  mkdirSync(dir);
  const link = path.join(dir, "lib.mjs");
  symlinkSync(lib, link);
  assert.equal(runCli(goodEnv, { script: link }).status, 1);
});

test("the guard step runs exactly the CLI, and the library file name appears nowhere else in the workflow", () => {
  const lines = workflow.split("\n");
  const guardRuns = lines.filter((l) => /^\s+run: node scripts\/canary-deploy-guard-cli\.mjs$/.test(l));
  assert.equal(guardRuns.length, 1);
  assert.ok(!workflow.includes("canary-deploy-guard.mjs"), "the library is never run by the workflow");
  const nodeGuardLines = lines.filter((l) => /\bnode\b.*canary-deploy-guard/.test(l) && !l.includes(".test.mjs"));
  assert.deepEqual(
    nodeGuardLines.map((l) => l.trim()),
    ["run: node scripts/canary-deploy-guard-cli.mjs"],
  );
});

test("the guard refuses a RELEASE_COMMAND key in the Fly config", () => {
  for (const line of ['RELEASE_COMMAND = "1"', "RELEASE_COMMAND=1", '  RELEASE_COMMAND = "1"']) {
    const bad = toml.replace('SS_ENV = "canary"', `SS_ENV = "canary"\n${line}`);
    assert.notEqual(bad, toml);
    assert.ok(checkCanaryTarget({ ...good, toml: bad }).some((p) => p.includes("RELEASE_COMMAND")), line);
  }
  assert.doesNotMatch(toml, /^\s*RELEASE_COMMAND\s*=/m);
  assert.deepEqual(checkCanaryTarget(good), []);
});

test("the toml warns that the release machine inherits [env], so no timeout may be added without checking migrations", () => {
  assert.match(toml, /The release machine inherits everything in \[env\] below/);
  assert.match(toml, /do not\n# add a statement or lock timeout/);
  assert.doesNotMatch(toml, /^BUZZ_DB_(STATEMENT|LOCK)_TIMEOUT_MS\s*=/m);
});

test("the toml lists every secret the relay needs to start, including its own key", () => {
  const header = toml.slice(0, toml.indexOf("app = "));
  for (const name of ["DATABASE_URL", "SS_MIGRATION_DATABASE_URL", "REDIS_URL", "SS_SECRETS_KEK", "SS_MAIL_FROM", "BUZZ_RELAY_PRIVATE_KEY"]) {
    assert.ok(header.includes(name), name);
  }
});
