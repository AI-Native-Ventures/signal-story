import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(
  new URL("../scripts/check-locales.mjs", import.meta.url),
);
const fixtures = fileURLToPath(new URL("./fixtures/", import.meta.url));

function run(localesDir, ...flags) {
  const result = spawnSync(
    process.execPath,
    [script, "--locales", localesDir, ...flags],
    { encoding: "utf8" },
  );
  return {
    status: result.status,
    out: `${result.stdout}${result.stderr}`,
    lines: `${result.stdout}${result.stderr}`
      .split("\n")
      .filter((line) => line.length > 0),
  };
}

test("check:fr passes a complete, clean French catalogue", () => {
  const r = run(join(fixtures, "ok"));
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /French catalogue is complete/);
});

test("check:fr catches a key with no French key", () => {
  const r = run(join(fixtures, "missing-key"));
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /greeting\.bye: missing in French/);
  assert.equal(
    r.lines.filter((l) => !l.startsWith("check:fr")).length,
    1,
    r.out,
  );
});

test("check:fr catches placeholders that differ", () => {
  const r = run(join(fixtures, "placeholder-mismatch"));
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /greeting\.hello: placeholders differ/);
  assert.match(r.out, /\{name\}/);
  assert.match(r.out, /\{nom\}/);
  assert.equal(
    r.lines.filter((l) => !l.startsWith("check:fr")).length,
    1,
    r.out,
  );
});

test("check:fr catches an em-dash in a French value", () => {
  const r = run(join(fixtures, "em-dash"));
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /greeting\.bye: French text holds an em-dash/);
  assert.equal(
    r.lines.filter((l) => !l.startsWith("check:fr")).length,
    1,
    r.out,
  );
});

test("check:fr catches untranslated copy that is not on the allow list", () => {
  const r = run(join(fixtures, "untranslated"));
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /inbox\.count: French text is identical to English/);
  // brand.name is identical too but is on the allow list, so it is not named.
  assert.doesNotMatch(r.out, /brand\.name/);
  assert.equal(
    r.lines.filter((l) => !l.startsWith("check:fr")).length,
    1,
    r.out,
  );
});

test("check:fr catches a French key that has no English key", () => {
  const r = run(join(fixtures, "extra-key"));
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /greeting\.welcome: French key has no English key/);
  assert.equal(
    r.lines.filter((l) => !l.startsWith("check:fr")).length,
    1,
    r.out,
  );
});

test("the allow list is what lets brand.name stay identical", () => {
  const dir = mkdtempSync(join(tmpdir(), "ss-check-fr-"));
  try {
    cpSync(join(fixtures, "ok"), dir, { recursive: true });
    rmSync(join(dir, "fr", "allow-identical.txt"));
    const r = run(dir);
    assert.equal(r.status, 1, r.out);
    assert.match(r.out, /brand\.name: French text is identical to English/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a wildcard on the allow list covers every key under the prefix", () => {
  const dir = mkdtempSync(join(tmpdir(), "ss-check-fr-"));
  try {
    cpSync(join(fixtures, "untranslated"), dir, { recursive: true });
    writeFileSync(
      join(dir, "fr", "allow-identical.txt"),
      "# prefixes\nbrand.*\ninbox.*\n",
    );
    // inbox.count is identical to English, and only the inbox.* wildcard allows it.
    const r = run(dir);
    assert.equal(r.status, 0, r.out);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("with no French catalogue it reports so and exits 0", () => {
  const r = run(join(fixtures, "no-french"));
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /no French catalogue yet/);
});

test("the flag that requires French fails when there is none", () => {
  const r = run(join(fixtures, "no-french"), "--require-french");
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /no French catalogue yet/);
});

test("today's tree passes: no French catalogue yet, exit 0", () => {
  const result = spawnSync(process.execPath, [script], { encoding: "utf8" });
  assert.equal(result.status, 0, `${result.stdout}${result.stderr}`);
  assert.match(result.stdout, /no French catalogue yet/);
});
