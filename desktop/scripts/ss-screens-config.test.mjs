// What `pnpm test:screens` collects: the board pixel check, the harness's own tests, and the behaviour specs that live
// beside screens (src/ss/screens/**/*.spec.ts). Asked of Playwright itself (`--list`), so the one testMatch is tested.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const desktopDir = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);
const cli = createRequire(import.meta.url).resolve("@playwright/test/cli");

function list(cwd, config) {
  const run = spawnSync(
    process.execPath,
    [cli, "test", "--list", "--config", config],
    { cwd, encoding: "utf8" },
  );
  assert.equal(run.status, 0, `playwright --list failed: ${run.stderr}`);
  return run.stdout;
}

test("test:screens collects the pixel check, the harness tests and behaviour specs beside screens", async () => {
  // The real config's own testDir and testMatch, applied to a throwaway tree in the temp folder (never to src/): a
  // killed run leaves nothing behind that the screens run or `--changed` could pick up.
  const real = (
    await import(
      pathToFileURL(path.join(desktopDir, "playwright.screens.config.ts")).href
    )
  ).default;
  assert.equal(real.testDir, ".");
  const root = mkdtempSync(path.join(tmpdir(), "ss-collect-probe-"));
  try {
    const spec = [
      'import { expect, test } from "@playwright/test";',
      'test("probe behaviour", () => { expect(1).toBe(1); });',
      "",
    ].join("\n");
    for (const file of [
      "src/ss/screens/Probe.spec.ts",
      "src/ss/screens/sub/Deeper.spec.ts",
      "tests/visual/ss-screens.browser.spec.ts",
      "tests/visual/ss-harness.browser.spec.ts",
      "tests/e2e/other.spec.ts",
      "src/features/Other.spec.ts",
    ]) {
      mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
      writeFileSync(path.join(root, file), spec);
    }
    // The probe specs import Playwright: let them find desktop's copy.
    symlinkSync(
      path.join(desktopDir, "node_modules"),
      path.join(root, "node_modules"),
      "junction",
    );
    writeFileSync(
      path.join(root, "probe.config.mjs"),
      `export default ${JSON.stringify({ testDir: real.testDir, testMatch: real.testMatch })};\n`,
    );
    const out = list(root, "probe.config.mjs");
    assert.match(out, /Probe\.spec\.ts.*probe behaviour/);
    assert.match(out, /Deeper\.spec\.ts.*probe behaviour/);
    assert.match(out, /ss-screens\.browser\.spec\.ts/);
    assert.match(out, /ss-harness\.browser\.spec\.ts/);
    assert.doesNotMatch(out, /other\.spec\.ts/);
    assert.doesNotMatch(out, /Other\.spec\.ts/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("the real screens config lists the pixel check and the harness tests, and none of the other specs of desktop", () => {
  const out = list(desktopDir, "playwright.screens.config.ts");
  assert.match(out, /ss-screens\.browser\.spec\.ts/);
  assert.match(out, /ss-harness\.browser\.spec\.ts/);
  assert.doesNotMatch(out, /tests[\\/]e2e[\\/]/);
  assert.doesNotMatch(out, /visual-compare\.spec/);
});
