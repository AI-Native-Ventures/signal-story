import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import {
  createDeepLinkRouter,
  deepLinkSchemesFromConfig,
} from "./deep-links.mjs";

const desktopRoot = new URL("../", import.meta.url);
const config = JSON.parse(
  await readFile(new URL("src-tauri/tauri.conf.json", desktopRoot), "utf8"),
);
const schemes = deepLinkSchemesFromConfig(config);
const TOKEN = "Ab3-_".repeat(9).slice(0, 43);

function fakeHost() {
  const calls = [];
  return { calls, request: async (...args) => calls.push(args) };
}

const settle = () => new Promise((resolve) => setImmediate(resolve));

test("the signalstory scheme is one the app registers", () => {
  assert.ok(schemes.includes("signalstory"));
});

test("a signalstory://auth link goes to the sign-in screen and never to the native host", async () => {
  const host = fakeHost();
  const tokens = [];
  let reveals = 0;
  const router = createDeepLinkRouter({
    host,
    schemes,
    revealWindow: () => reveals++,
    onAuthLink: (token) => tokens.push(token),
  });
  const url = `signalstory://auth?t=${TOKEN}`;

  const prevented = [];
  router.handleOpenUrl({ preventDefault: () => prevented.push(true) }, url);
  router.handleSecondInstance(["/Applications/Signal Story.exe", url]);
  router.handleInitialArgv(["/work/desktop/electron/main.mjs", url]);
  await settle();

  assert.deepEqual(prevented, [true]);
  // The same link seen three ways within the dedupe window is delivered once.
  assert.deepEqual(tokens, [TOKEN]);
  assert.equal(reveals, 1);
  assert.deepEqual(host.calls, []);
});

test("a link that arrives before the host is ready still reaches the sign-in screen at once", async () => {
  const tokens = [];
  const router = createDeepLinkRouter({
    schemes,
    revealWindow() {},
    onAuthLink: (token) => tokens.push(token),
  });
  router.handleOpenUrl(
    { preventDefault() {} },
    `signalstory://auth?t=${TOKEN}`,
  );
  await settle();
  assert.deepEqual(tokens, [TOKEN]);

  const host = fakeHost();
  await router.setHost(host);
  assert.deepEqual(host.calls, []);
});

test("a signalstory://auth link that is not a well-formed sign-in link is dropped without a trace", async () => {
  const host = fakeHost();
  const tokens = [];
  const errors = [];
  let reveals = 0;
  const router = createDeepLinkRouter({
    host,
    schemes,
    revealWindow: () => reveals++,
    onAuthLink: (token) => tokens.push(token),
    onError: (error) => errors.push(error),
  });
  for (const url of [
    "signalstory://auth?t=short",
    `signalstory://auth?t=${TOKEN}&x=1`,
    `signalstory://user:pw@auth?t=${TOKEN}`,
    `signalstory://auth:80?t=${TOKEN}`,
  ]) {
    router.handleOpenUrl({ preventDefault() {} }, url);
  }
  await settle();
  assert.deepEqual(tokens, []);
  assert.deepEqual(host.calls, []);
  assert.deepEqual(errors, []);
  assert.equal(reveals, 0);
});

test("other signalstory links still go to the native host", async () => {
  const host = fakeHost();
  const tokens = [];
  const router = createDeepLinkRouter({
    host,
    schemes,
    revealWindow() {},
    onAuthLink: (token) => tokens.push(token),
  });
  const url = "signalstory://join?relay=wss%3A%2F%2Fcanary.example&code=abc";
  router.handleOpenUrl({ preventDefault() {} }, url);
  await settle();
  assert.deepEqual(tokens, []);
  assert.equal(host.calls.length, 1);
});

test("the retired colony and buzz schemes are not routed anywhere", async () => {
  const host = fakeHost();
  const tokens = [];
  const router = createDeepLinkRouter({
    host,
    schemes,
    revealWindow() {},
    onAuthLink: (token) => tokens.push(token),
  });
  for (const url of [
    "colony://join?relay=wss%3A%2F%2Fcanary.example&code=abc",
    "buzz://message?channel=1&id=2",
    `colony://auth?t=${TOKEN}`,
  ]) {
    router.handleOpenUrl({ preventDefault() {} }, url);
  }
  await settle();
  assert.deepEqual(tokens, []);
  assert.deepEqual(host.calls, []);
});
