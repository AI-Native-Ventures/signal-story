import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import ProofReporter, { testLine } from "./proof-reporter.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const uiDir = path.resolve(here, "..");
const reporterFile = path.join(here, "proof-reporter.mjs");

/** The parts of Playwright's TestCase the reporter reads. titlePath is ["", project, file, ...describes, title]. */
const fakeTest = (over = {}) => ({
  title: "Enter activates: buttons-a",
  retries: 0,
  location: { file: "/repo/packages/ui/test/buttons.spec.ts" },
  titlePath: () => ["", "", "buttons.spec.ts", "keyboard", "Enter activates: buttons-a"],
  ...over,
});
const readLines = (dir) =>
  readFileSync(path.join(dir, "tests.jsonl"), "utf8")
    .trim()
    .split("\n")
    .map((l) => JSON.parse(l));

test("testLine gives title, the file relative to the test dir, the status and the describe path", () => {
  const line = testLine(fakeTest(), { status: "passed", retry: 0, duration: 12 }, "/repo/packages/ui/test");
  assert.deepEqual(line, { title: "Enter activates: buttons-a", file: "buttons.spec.ts", status: "passed", retry: 0, suite: "keyboard", duration: 12 });
});

test("testLine keeps nested describes and has an empty suite for a top-level test", () => {
  const nested = fakeTest({ titlePath: () => ["", "", "choices.spec.ts", "choices segmented", "admin", "one tab stop"] });
  assert.equal(testLine(nested, { status: "failed", duration: 1 }, "/repo/packages/ui/test").suite, "choices segmented > admin");
  const top = fakeTest({ titlePath: () => ["", "", "buttons.spec.ts", "a top level test"] });
  assert.equal(testLine(top, { status: "skipped", duration: 1 }, "/repo/packages/ui/test").suite, "");
});

test("testLine writes a file in a nested folder with forward slashes", () => {
  const t = fakeTest({ location: { file: "/repo/packages/ui/test/sub/x.spec.ts" } });
  assert.equal(testLine(t, { status: "passed", duration: 1 }, "/repo/packages/ui/test").file, "sub/x.spec.ts");
});

test("the reporter appends one line per finished test, and only the last attempt of a retried one", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "reporter-"));
  try {
    const r = new ProofReporter({ dir });
    r.onBegin({ projects: [{ testDir: "/repo/packages/ui/test" }], rootDir: "/repo" });
    const flaky = fakeTest({ title: "flaky", retries: 1 });
    r.onTestEnd(flaky, { status: "failed", retry: 0, duration: 1 });
    r.onTestEnd(flaky, { status: "passed", retry: 1, duration: 1 });
    const broken = fakeTest({ title: "broken", retries: 1 });
    r.onTestEnd(broken, { status: "failed", retry: 0, duration: 1 });
    r.onTestEnd(broken, { status: "timedOut", retry: 1, duration: 1 });
    r.onTestEnd(fakeTest({ title: "skipped", retries: 1 }), { status: "skipped", retry: 0, duration: 0 });
    r.onTestEnd(fakeTest({ title: "plain", retries: 0 }), { status: "failed", retry: 0, duration: 1 });
    assert.deepEqual(readLines(dir).map((l) => [l.title, l.status, l.retry]), [
      ["flaky", "passed", 1],
      ["broken", "timedOut", 1],
      ["skipped", "skipped", 0],
      ["plain", "failed", 0],
    ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("without a dir the reporter writes nothing", () => {
  const saved = process.env.SS_PROOF_DIR;
  delete process.env.SS_PROOF_DIR;
  const dir = mkdtempSync(path.join(tmpdir(), "reporter-"));
  try {
    const r = new ProofReporter({});
    r.onBegin({ projects: [{ testDir: dir }], rootDir: dir });
    r.onTestEnd(fakeTest(), { status: "passed", retry: 0, duration: 1 });
    assert.equal(existsSync(path.join(dir, "tests.jsonl")), false);
  } finally {
    if (saved !== undefined) process.env.SS_PROOF_DIR = saved;
    rmSync(dir, { recursive: true, force: true });
  }
});

test("inside a real Playwright run: pass, fail, skip, a nested describe and a flaky test come out right", () => {
  // The folder is under packages/ui so the spec files resolve @playwright/test; it is removed at the end.

  const work = mkdtempSync(path.join(uiDir, ".reporter-test-"));
  const out = path.join(work, "out");
  try {
    writeFileSync(
      path.join(work, "playwright.config.mjs"),
      `export default { testDir: ".", testMatch: "**/*.pw.mjs", outputDir: ${JSON.stringify(path.join(work, "pw-out"))}, retries: 1, workers: 1, reporter: [[${JSON.stringify(reporterFile)}, { dir: ${JSON.stringify(out)} }]] };\n`,
    );
    writeFileSync(
      path.join(work, "sample.pw.mjs"),
      [
        'import { expect, test } from "@playwright/test";',
        'test("passes", () => {});',
        'test("fails", () => { expect(1).toBe(2); });',
        'test.skip("is skipped", () => {});',
        'test.describe("outer", () => { test.describe("inner", () => { test("nested", () => {}); }); });',
        'test("flaky", ({}, info) => { if (info.retry === 0) throw new Error("first attempt"); });',
        "",
      ].join("\n"),
    );
    const cli = createRequire(path.join(uiDir, "package.json")).resolve("@playwright/test/cli");
    const run = spawnSync(process.execPath, [cli, "test", "-c", path.join(work, "playwright.config.mjs")], { cwd: uiDir, encoding: "utf8", timeout: 60_000 });
    assert.equal(run.status, 1, `one test is meant to fail\n${run.stdout}\n${run.stderr}`);
    const lines = readLines(out);
    const by = Object.fromEntries(lines.map((l) => [l.title, l]));
    assert.equal(lines.length, 5, "one line per test, the flaky test's failed first attempt is not a line");
    assert.deepEqual(
      Object.fromEntries(lines.map((l) => [l.title, l.status])),
      { passes: "passed", fails: "failed", "is skipped": "skipped", nested: "passed", flaky: "passed" },
    );
    assert.equal(by.flaky.retry, 1);
    assert.equal(by.fails.retry, 1);
    assert.equal(by.nested.suite, "outer > inner");
    assert.equal(by.passes.suite, "");
    assert.equal(by.passes.file, "sample.pw.mjs");
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});
