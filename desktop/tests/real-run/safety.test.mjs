import assert from "node:assert/strict";
import { mkdtemp, readFile, mkdir, realpath, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  assertSafeDiagnostics,
  brandingFindings,
  fileReferenceVerdict,
  cleanEnvironment,
  outsideRepo,
  redact,
  sandboxPolicy,
  teammateVerdict,
} from "./safety.mjs";
import { Evidence } from "./report.mjs";

// These exercise the report and safety seams used by the runner, not product UI.
test("launch environment drops inherited signing material, auth and mock overrides", () => {
  const actual = cleanEnvironment(
    {
      HOME: "/Users/test",
      PATH: "/bin",
      GH_TOKEN: "fixture",
      BUZZ_PRIVATE_KEY: "fixture",
      COLONY_NATIVE_HOST: "fixture",
      COLONY_ELECTRON_SMOKE: "1",
      ANTHROPIC_API_KEY: "fixture",
      CI: "1",
    },
    "/private/profile",
    "https://relay.example.com",
  );
  assert.equal(actual.HOME, "/Users/test");
  for (const key of [
    "GH_TOKEN",
    "BUZZ_PRIVATE_KEY",
    "COLONY_NATIVE_HOST",
    "COLONY_ELECTRON_SMOKE",
    "ANTHROPIC_API_KEY",
    "CI",
  ])
    assert.equal(actual[key], undefined);
  assert.equal(actual.COLONY_ELECTRON_USER_DATA, "/private/profile");
});

test("branding scan is case-insensitive, includes the symbol, and avoids ordinary substrings", () => {
  assert.deepEqual(
    brandingFindings("Colony Scout, honeycomb and pollenation"),
    [],
  );
  assert.equal(
    brandingFindings(["bUZZ", "Fizz", "Honey", "Pollen", "\u{1f41d}"].join(" "))
      .length,
    5,
  );
});

test("mention roster check rejects foreign identities and unbound persona suggestions", () => {
  const a = "a".repeat(64),
    b = "b".repeat(64),
    c = "c".repeat(64);
  assert.equal(teammateVerdict([a, b], [a, b], "").status, "PASS");
  assert.equal(teammateVerdict([c], [a, b], "").status, "FAIL");
  assert.equal(teammateVerdict(["persona-role"], [a, b], "").status, "FAIL");
  assert.equal(teammateVerdict([a], [a, b], a).status, "FAIL");
  assert.equal(teammateVerdict([], [a], "").status, "BLOCKED");
});

test("sandbox policy confines legacy stores without suppressing code-signing services", () => {
  const { policy, nativeDir } = sandboxPolicy(
    "/private/profile",
    "/private/probe",
    "/Users/test",
  );
  assert.match(policy, /deny mach-lookup/u);
  assert.match(policy, /com\.apple\.securityd/u);
  assert.match(policy, /Library\/Keychains/u);
  assert.match(policy, /Users\/test\/\.buzz/u);
  assert.doesNotMatch(policy, /security\|Security/u);
  assert.match(
    nativeDir,
    /za\.co\.signalstory\.admin\.electron\.[a-f0-9]{16}$/u,
  );
});

test("sandbox policy denies the Signal Story stores as well as the old ones", () => {
  const { policy } = sandboxPolicy(
    "/private/profile",
    "/private/probe",
    "/Users/test",
  );
  const support = "/Users/test/Library/Application Support";
  for (const denied of [
    "/Users/test/.signal-story",
    "/Users/test/.signal-story-dev",
    `${support}/za.co.signalstory.admin`,
    `${support}/za.co.signalstory.admin.dev`,
    `${support}/Signal Story`,
    `${support}/Signal Story Dev`,
    "/Users/test/.colony",
    "/Users/test/.buzz",
    `${support}/xyz.block.buzz.app`,
    `${support}/Colony Electron`,
  ]) {
    assert.ok(
      policy.includes(`(subpath ${JSON.stringify(denied)})`),
      `${denied} is not denied`,
    );
  }
});

test("redaction removes signing formats, authorization and common tokens", () => {
  assert.doesNotMatch(
    redact(
      `nsec1${"q".repeat(70)} Bearer fixture-token ${"a".repeat(64)} sk-fixture-credential`,
    ),
    /nsec1|fixture-token|fixture-credential|a{64}/u,
  );
});

test("failed operations remain failed and locator arguments never enter the report", async () => {
  const folder = await mkdtemp(path.join(os.tmpdir(), "colony-report-test-"));
  try {
    const evidence = new Evidence(folder, {
      mode: "Contract test",
      scope: "No app run.",
    });
    const privateArgument = "private-locator-argument";
    assert.equal(
      await evidence.step("Account", null, async () => {
        throw new Error(privateArgument);
      }),
      false,
    );
    const json = await readFile(path.join(folder, "results.json"), "utf8");
    assert.ok(!json.includes(privateArgument));
    assert.equal(JSON.parse(json).rows[0].status, "FAIL");
    assert.equal(JSON.parse(json).rows[1].status, "BLOCKED");
    assert.doesNotMatch(
      await readFile(path.join(folder, "index.html"), "utf8"),
      /undefined/u,
    );
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
});

test("artifacts cannot be written inside the checkout", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "colony-path-test-"));
  try {
    const child = path.join(root, "child");
    await mkdir(child);
    assert.throws(() => outsideRepo(child, root), /outside/u);
    assert.equal(outsideRepo(root, child), await realpath(root));
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("file references pass only as plain text unless real opening was observed", () => {
  assert.equal(fileReferenceVerdict(["notes.md"], []).status, "PASS");
  assert.equal(fileReferenceVerdict([], []).status, "BLOCKED");
  assert.equal(
    fileReferenceVerdict(["notes.md"], [{ tag: "a", href: "#" }]).status,
    "FAIL",
  );
  assert.equal(
    fileReferenceVerdict(["notes.md"], [{ tag: "a", href: "file:///notes.md" }])
      .status,
    "BLOCKED",
  );
  assert.equal(
    fileReferenceVerdict(["notes.md"], [{ tag: "button", href: null }]).status,
    "BLOCKED",
  );
});

test("debug tracing is rejected before automation can fill secret fields", () => {
  assert.throws(() => assertSafeDiagnostics({ DEBUG: "pw:api" }), /Disable/u);
  assert.throws(() => assertSafeDiagnostics({ PWDEBUG: "1" }), /Disable/u);
  assert.doesNotThrow(() => assertSafeDiagnostics({}));
});
