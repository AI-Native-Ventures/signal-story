// SCREENS_P6 (desktop/tests/visual/screens.p6.ts): the Phase 6 screens, collected from every
// desktop/tests/visual/p6/*.screens.ts file so no two UI tasks edit one shared list, then spread into the registry.
import assert from "node:assert/strict";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { SCREENS } from "./screens.ts";
import {
  SCREENS_P6,
  addPhase6,
  collectP6Parts,
  mergeP6Parts,
  mergeRegistries,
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

test("a board in both screens.ts and a p6 file throws at load and names the key and both files", () => {
  const base = { "admin/Pipeline": loader, "admin/SignIn": loader };
  const { screens, owners } = collectP6Parts({
    "./p6/agents.screens.ts": { "admin/Pipeline": loader },
  });
  assert.throws(
    () => mergeRegistries(base, screens, owners),
    /admin\/Pipeline.*desktop\/src\/ss\/harness\/screens\.ts.*\.\/p6\/agents\.screens\.ts/s,
  );
});

test("mergeRegistries joins the two lists without losing or replacing an entry", () => {
  const a = () => Promise.resolve(() => null);
  const b = () => Promise.resolve(() => null);
  const merged = mergeRegistries(
    { "admin/Zed": a },
    { "admin/Alpha": b },
    { "admin/Alpha": "./p6/x.screens.ts" },
  );
  assert.deepEqual(Object.keys(merged), ["admin/Alpha", "admin/Zed"]);
  assert.equal(merged["admin/Zed"], a);
  assert.equal(merged["admin/Alpha"], b);
});

test("the registry the harness walks is built through the duplicate check", () => {
  // addPhase6 is what screens.ts calls: it refuses a base entry that SCREENS_P6 also has.
  for (const key of Object.keys(SCREENS_P6)) {
    assert.throws(() => addPhase6({ [key]: loader }), new RegExp(key));
  }
  assert.doesNotThrow(() => addPhase6({}));
  // And screens.ts really builds SCREENS with it (the seam, so removing the call fails this test).
  const source = readFileSync(
    path.join(path.dirname(fileURLToPath(import.meta.url)), "screens.ts"),
    "utf8",
  );
  assert.match(
    source,
    /export const SCREENS[^=]*=\s*addPhase6\(SCREENS_BASE\)/,
  );
});

test("addPhase6 throws on a base key that a real p6 entry would also write (positive control)", () => {
  const parts = { "./p6/t.screens.ts": { "admin/Pipeline": loader } };
  const { screens, owners } = collectP6Parts(parts);
  assert.throws(
    () => mergeRegistries({ "admin/Pipeline": loader }, screens, owners),
    /admin\/Pipeline/,
  );
});
