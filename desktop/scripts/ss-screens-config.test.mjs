// What `pnpm test:screens` collects: the board pixel check, the harness's own tests, and the behaviour specs that live
// beside screens (src/ss/screens/**/*.spec.ts). Asked of Playwright itself (`--list`), so the one testMatch is tested.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const desktopDir = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);

function listed() {
  const cli = createRequire(import.meta.url).resolve("@playwright/test/cli");
  const run = spawnSync(
    process.execPath,
    [cli, "test", "--list", "--config", "playwright.screens.config.ts"],
    { cwd: desktopDir, encoding: "utf8" },
  );
  assert.equal(run.status, 0, `playwright --list failed: ${run.stderr}`);
  return run.stdout;
}

test("test:screens collects the pixel check, the harness tests and behaviour specs beside screens", () => {
  // A probe in its own sub folder: nothing else reads sub folders of screens/, and it is removed again.
  const dir = path.join(
    desktopDir,
    "src",
    "ss",
    "screens",
    `__collect_probe_${process.pid}__`,
  );
  mkdirSync(dir, { recursive: true });
  try {
    writeFileSync(
      path.join(dir, "Probe.spec.ts"),
      'import { expect, test } from "@playwright/test";\ntest("probe behaviour", () => { expect(1).toBe(1); });\n',
    );
    const out = listed();
    assert.match(out, /ss-screens\.browser\.spec\.ts/);
    assert.match(out, /ss-harness\.browser\.spec\.ts/);
    assert.match(out, /Probe\.spec\.ts.*probe behaviour/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("test:screens does not collect the other Playwright specs of the desktop folder", () => {
  const out = listed();
  assert.doesNotMatch(out, /tests[\\/]e2e[\\/]/);
  assert.doesNotMatch(out, /visual-compare\.spec/);
});
