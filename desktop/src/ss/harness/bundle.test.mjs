// R42: the desktop harness bundle holds the admin strings only. @signal-story/i18n picks its string files by the resolve
// condition "ss-admin" (desktop/vite.ss-harness.config.ts), so no ss-client file (the owner's screens) is in a desktop
// bundle. This builds the real harness (in memory, nothing written) and reads which modules went in.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { build, resolveConfig } from "vite";

test("the desktop harness bundle loads files.admin.ts and no client string file", {
  timeout: 180_000,
}, async () => {
  const result = await build({
    configFile: path.resolve(
      import.meta.dirname,
      "../../../vite.ss-harness.config.ts",
    ),
    logLevel: "silent",
    build: { write: false, minify: false },
  });
  const outputs = (Array.isArray(result) ? result : [result]).flatMap((r) =>
    "output" in r ? r.output : [],
  );
  const chunks = outputs.filter((o) => o.type === "chunk");
  const modules = chunks.flatMap((c) => Object.keys(c.modules));
  const lists = modules
    .filter((m) =>
      /packages\/i18n\/src\/files\.(?:vite|client|entrepreneur|admin|node)\.ts$/.test(m),
    )
    .map((m) => path.basename(m));
  assert.deepEqual(
    lists.sort(),
    ["files.admin.ts"],
    `the bundle must hold one locale list, the admin one: ${lists}`,
  );
  assert.ok(
    modules.some((m) => m.endsWith("locales/ss-admin/legacy.en.json")),
    "the legacy desktop strings are in the desktop bundle",
  );
  assert.ok(
    modules.some((m) => m.endsWith("locales/ss-admin/library.en.json")),
    "the admin-only library strings are in the desktop bundle",
  );
  assert.equal(
    modules.filter((m) => m.includes("locales/ss-client/")).length,
    0,
    "no ss-client file in the desktop bundle",
  );
  assert.ok(
    !chunks.some((c) => c.code.includes("locales/ss-client/")),
    "no ss-client path in the desktop bundle code",
  );
  assert.equal(
    modules.filter((m) => m.includes("locales/ss-entrepreneur/")).length,
    0,
    "no ss-entrepreneur file in the desktop bundle",
  );
  assert.ok(
    !chunks.some((c) => c.code.includes("locales/ss-entrepreneur/")),
    "no ss-entrepreneur path in the desktop bundle code",
  );
  // And none of the entrepreneur portal's own words: every long value of every ss-entrepreneur file, in any chunk.
  const folder = path.resolve(import.meta.dirname, "../../../../packages/i18n/locales/ss-entrepreneur");
  const values = [];
  const walk = (node) => {
    if (typeof node === "string") values.push(node);
    else if (node !== null && typeof node === "object") for (const v of Object.values(node)) walk(v);
  };
  for (const file of readdirSync(folder).filter((f) => f.endsWith(".json")))
    walk(JSON.parse(readFileSync(path.join(folder, file), "utf8")));
  assert.ok(values.length > 3, `the entrepreneur string files are read (${values.length} values)`);
  // The harness entry loads every fixture (ui-refs/fixtures/*/*.json), entrepreneur ones included: a board word a
  // fixture carries (a hint line, a lesson title) is in the chunk as fixture data, not as leaked locale copy. The
  // entrepreneur bundle test allows the same fixture words for the same reason. Values only a locale file holds
  // are still checked.
  const fixturesDir = path.resolve(import.meta.dirname, "../../../../ui-refs/fixtures/entrepreneur");
  const fixtureValues = [];
  const walkFixture = (node) => {
    if (typeof node === "string") fixtureValues.push(node);
    else if (node !== null && typeof node === "object") for (const v of Object.values(node)) walkFixture(v);
  };
  for (const file of readdirSync(fixturesDir).filter((f) => f.endsWith(".json")))
    walkFixture(JSON.parse(readFileSync(path.join(fixturesDir, file), "utf8")));
  const fixtureSet = new Set(fixtureValues);
  for (const value of values.filter(
    (v) => v.length >= 20 && !fixtureSet.has(v),
  ))
    assert.ok(
      !chunks.some((c) => c.code.includes(value)),
      `entrepreneur copy in the desktop bundle: ${value}`,
    );
});

test("the Colony desktop app config also names the ss-admin surface", async () => {
  const config = await resolveConfig(
    {
      configFile: path.resolve(import.meta.dirname, "../../../vite.config.ts"),
      logLevel: "silent",
    },
    "build",
    "production",
  );
  assert.ok(
    config.resolve.conditions.includes("ss-admin"),
    `conditions: ${config.resolve.conditions}`,
  );
  assert.ok(!config.resolve.conditions.includes("ss-client"));
  assert.ok(!config.resolve.conditions.includes("ss-entrepreneur"));
});
