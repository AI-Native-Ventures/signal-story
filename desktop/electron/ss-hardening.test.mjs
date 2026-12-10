// Fix round 1 for the sign-in plumbing: where an installed app may talk to, and what the link router remembers.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import {
  createDeepLinkRouter,
  deepLinkSchemesFromConfig,
} from "./deep-links.mjs";
import { apiBaseFromEnv } from "./ss-auth.mjs";

const TOKEN = "Ab3-_".repeat(9).slice(0, 43);

test("a packaged app takes SS_API_BASE only when it is this computer", () => {
  const packaged = { packaged: true };
  for (const loopback of [
    "http://127.0.0.1:5741",
    "http://localhost:5741",
    "http://[::1]:5741",
  ]) {
    assert.equal(
      apiBaseFromEnv({ SS_API_BASE: loopback }, packaged),
      loopback,
      loopback,
    );
  }
  // A remote https host is fine for a development run and refused for an installed app.
  const remote = { SS_API_BASE: "https://api.example.test" };
  assert.equal(apiBaseFromEnv(remote, packaged), null);
  assert.equal(
    apiBaseFromEnv(remote, { packaged: false }),
    "https://api.example.test",
  );
  assert.equal(apiBaseFromEnv(remote), "https://api.example.test");
});

test("main.mjs hands the packaged flag to both the API base and the renderer's config", async () => {
  const main = await readFile(new URL("./main.mjs", import.meta.url), "utf8");
  assert.match(
    main,
    /apiBaseFromEnv\(process\.env, \{ packaged: app\.isPackaged \}\)/,
  );
  assert.match(main, /packaged: app\.isPackaged/);
});

test("the link router's duplicate memory never holds the token", async () => {
  const config = JSON.parse(
    await readFile(
      new URL("../src-tauri/tauri.conf.json", import.meta.url),
      "utf8",
    ),
  );
  const router = createDeepLinkRouter({
    host: { request: async () => {} },
    schemes: deepLinkSchemesFromConfig(config),
    revealWindow: () => {},
    onAuthLink: () => {},
  });
  const keys = [];
  const realSet = Map.prototype.set;
  Map.prototype.set = function (key, value) {
    keys.push(String(key));
    return realSet.call(this, key, value);
  };
  try {
    router.handleOpenUrl(
      { preventDefault() {} },
      `signalstory://auth?t=${TOKEN}`,
    );
    await new Promise((resolve) => setImmediate(resolve));
  } finally {
    Map.prototype.set = realSet;
  }
  assert.ok(keys.length > 0, "the link is remembered for the duplicate window");
  assert.deepEqual(
    keys.filter((key) => key.includes(TOKEN)),
    [],
  );
});
