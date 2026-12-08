import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  createBrowserSendRuleStore,
  normalizeBrowserSendRuleOrigin,
} from "./send-rules.mjs";

test("send rules persist per business across a store restart and can be removed", async (t) => {
  const userData = await mkdtemp(path.join(os.tmpdir(), "browser-send-rules-"));
  t.after(() => rm(userData, { recursive: true, force: true }));
  const first = createBrowserSendRuleStore(userData);

  assert.deepEqual(await first.list("business-one"), []);
  assert.deepEqual(
    await first.add("business-one", "https://web.whatsapp.com"),
    ["https://web.whatsapp.com"],
  );
  assert.deepEqual(await first.add("business-two", "https://example.com"), [
    "https://example.com",
  ]);

  const restarted = createBrowserSendRuleStore(userData);
  assert.deepEqual(await restarted.list("business-one"), [
    "https://web.whatsapp.com",
  ]);
  assert.equal(
    await restarted.has("business-one", "https://web.whatsapp.com"),
    true,
  );
  assert.deepEqual(
    await restarted.remove("business-one", "https://web.whatsapp.com"),
    [],
  );
  assert.deepEqual(
    await createBrowserSendRuleStore(userData).list("business-one"),
    [],
  );
  assert.deepEqual(await restarted.list("business-two"), [
    "https://example.com",
  ]);
  const saved = JSON.parse(
    await readFile(path.join(userData, "browser-send-rules.json"), "utf8"),
  );
  assert.deepEqual(saved.businesses, {
    "business-two": ["https://example.com"],
  });
});

test("send-rule storage accepts only exact HTTP(S) origins", async () => {
  for (const value of [
    "https://example.com/path",
    "https://user:secret@example.com",
    "file:///private/secret",
    "https://example.com/",
  ])
    assert.throws(() => normalizeBrowserSendRuleOrigin(value), TypeError);
  assert.equal(
    normalizeBrowserSendRuleOrigin("https://web.whatsapp.com"),
    "https://web.whatsapp.com",
  );
  const store = createBrowserSendRuleStore(path.join(os.tmpdir(), "rules"));
  assert.throws(
    () => store.add("business-one", "https://example.com/path"),
    TypeError,
  );
});
