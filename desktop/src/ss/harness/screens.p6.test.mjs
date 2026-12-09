// SCREENS_P6 (desktop/tests/visual/screens.p6.ts): the Phase 6 screens, collected from every
// desktop/tests/visual/p6/*.screens.ts file so no two UI tasks edit one shared list, then spread into the registry.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { SCREENS } from "./screens.ts";
import {
  SCREENS_P6,
  mergeP6Parts,
  readP6PartsFromDisk,
} from "../../../tests/visual/screens.p6.ts";

const loader = () => Promise.resolve(() => null);

test("SCREENS_P6 is a plain record of loaders", () => {
  assert.equal(typeof SCREENS_P6, "object");
  for (const [key, load] of Object.entries(SCREENS_P6)) {
    assert.match(key, /^(admin|client|entrepreneur)\/[A-Za-z0-9]+$/, key);
    assert.equal(typeof load, "function", key);
  }
});

test("every SCREENS_P6 entry is in the registry the harness and the pixel check walk", () => {
  for (const [key, load] of Object.entries(SCREENS_P6)) {
    assert.equal(SCREENS[key], load, `${key} must be spread into SCREENS`);
  }
});

test("the registry stays sorted with the Phase 6 entries spread in", () => {
  const keys = Object.keys(SCREENS);
  assert.deepEqual(keys, [...keys].sort());
});

test("mergeP6Parts joins every file's entries", () => {
  const merged = mergeP6Parts({
    "./p6/a.screens.ts": { "admin/Browser": loader },
    "./p6/b.screens.ts": { "admin/Agents": loader, "admin/AgentTools": loader },
  });
  assert.deepEqual(Object.keys(merged).sort(), [
    "admin/AgentTools",
    "admin/Agents",
    "admin/Browser",
  ]);
});

test("mergeP6Parts refuses the same board in two files and names both files", () => {
  assert.throws(
    () =>
      mergeP6Parts({
        "./p6/a.screens.ts": { "admin/Browser": loader },
        "./p6/b.screens.ts": { "admin/Browser": loader },
      }),
    /admin\/Browser.*a\.screens\.ts.*b\.screens\.ts/s,
  );
});

test("mergeP6Parts refuses a key that is not surface/Board", () => {
  assert.throws(
    () => mergeP6Parts({ "./p6/a.screens.ts": { Browser: loader } }),
    /Browser/,
  );
});

test("readP6PartsFromDisk reads every *.screens.ts in a folder and ignores other files", async () => {
  const dir = mkdtempSync(path.join(tmpdir(), "ss-p6-parts-"));
  try {
    mkdirSync(path.join(dir, "p6"));
    writeFileSync(
      path.join(dir, "p6", "one.screens.ts"),
      'export const SCREENS = { "admin/Alpha": () => Promise.resolve(() => null) };\n',
    );
    writeFileSync(
      path.join(dir, "p6", "two.screens.ts"),
      'export const SCREENS = { "admin/Beta": () => Promise.resolve(() => null) };\n',
    );
    writeFileSync(path.join(dir, "p6", ".gitkeep"), "");
    writeFileSync(path.join(dir, "p6", "notes.ts"), "throw new Error('x');\n");
    const parts = await readP6PartsFromDisk(path.join(dir, "p6"));
    assert.deepEqual(Object.keys(mergeP6Parts(parts)).sort(), [
      "admin/Alpha",
      "admin/Beta",
    ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
