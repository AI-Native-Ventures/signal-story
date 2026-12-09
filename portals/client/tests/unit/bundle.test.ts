// R42: the client portal bundle holds the client strings only. @signal-story/i18n picks its string files by the resolve
// condition "ss-client" (portals/client/vite.config.ts), so no ss-admin file (internal screen copy) reaches an owner's
// phone. This builds the real portal (both entries, in memory, nothing written) and reads which modules went in.
import assert from "node:assert/strict";
import path from "node:path";
import { test } from "node:test";
import { build } from "vite";

type Built = { modules: string[]; code: string };

async function buildPortal(): Promise<Built> {
  const result = await build({
    configFile: path.resolve(import.meta.dirname, "../../vite.config.ts"),
    logLevel: "silent",
    build: { write: false, minify: false },
  });
  const outputs = (Array.isArray(result) ? result : [result]).flatMap((r) => ("output" in r ? r.output : []));
  const chunks = outputs.filter((o) => o.type === "chunk");
  return {
    modules: chunks.flatMap((c) => Object.keys(c.modules)),
    code: chunks.map((c) => c.code).join("\n"),
  };
}

test("the client bundle loads files.client.ts and no admin or all-folders string list", { timeout: 120_000 }, async () => {
  const { modules, code } = await buildPortal();
  const lists = modules.filter((m) => /packages\/i18n\/src\/files\.(?:vite|client|admin|node)\.ts$/.test(m));
  assert.deepEqual(
    lists.map((m) => path.basename(m)).sort(),
    ["files.client.ts"],
    `the bundle must hold one locale list, the client one: ${lists.join(", ")}`,
  );
  assert.ok(modules.some((m) => m.endsWith("locales/ss-client/terms.en.json")), "the client Terms strings are in the bundle");
  assert.equal(modules.filter((m) => m.includes("locales/ss-admin/")).length, 0, "no ss-admin file in the client bundle");
  assert.ok(!code.includes("locales/ss-admin/"), "no ss-admin path in the client bundle code");
});
