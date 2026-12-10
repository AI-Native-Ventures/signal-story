import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import {
  createDeepLinkRouter,
  deepLinkSchemesFromConfig,
  isDeepLinkUrl,
  registerDeepLinkSchemes,
} from "./deep-links.mjs";

const desktopRoot = new URL("../", import.meta.url);
const config = JSON.parse(
  await readFile(new URL("src-tauri/tauri.conf.json", desktopRoot), "utf8"),
);
const schemes = deepLinkSchemesFromConfig(config);

function fakeHost() {
  const calls = [];
  return {
    calls,
    request: async (...args) => calls.push(args),
  };
}

test("reads and validates the app URL schemes from the Tauri config", () => {
  // signalstory:// is what the web invite page mints; signalstory:// stays for old links.
  assert.deepEqual(schemes, ["signalstory"]);
  assert.deepEqual(
    deepLinkSchemesFromConfig({
      plugins: {
        "deep-link": {
          desktop: { schemes: ["SignalStory", "bad value", 4, "signalstory"] },
        },
      },
    }),
    ["signalstory"],
  );
  assert.equal(
    isDeepLinkUrl("signalstory://message?channel=1&id=2", schemes),
    true,
  );
  assert.equal(
    isDeepLinkUrl(
      "signalstory://join?relay=wss%3A%2F%2Fa.example&code=b",
      schemes,
    ),
    true,
  );
  assert.equal(isDeepLinkUrl("SIGNALSTORY://connect?relay=x", schemes), true);
  assert.equal(isDeepLinkUrl("signalstory:/join", schemes), false);
  assert.equal(isDeepLinkUrl("signalstoryx://join", schemes), false);
  assert.equal(isDeepLinkUrl("https://example.test", schemes), false);
  assert.equal(isDeepLinkUrl("colony://join", schemes), false);
  assert.equal(isDeepLinkUrl("javascript:alert(1)", schemes), false);
});

test("registers URL schemes for packaged and development Electron apps", () => {
  const calls = [];
  const app = {
    setAsDefaultProtocolClient: (...args) => {
      calls.push(args);
      return true;
    },
  };

  assert.deepEqual(registerDeepLinkSchemes(app, schemes), [true]);
  assert.deepEqual(
    registerDeepLinkSchemes(app, schemes, {
      isDefaultApp: true,
      executablePath: "/Applications/Electron.app/Contents/MacOS/Electron",
      appPath: "/work/desktop",
    }),
    [true],
  );
  const developmentArguments = (scheme) => [
    scheme,
    "/Applications/Electron.app/Contents/MacOS/Electron",
    ["/work/desktop"],
  ];
  assert.deepEqual(calls, [
    ["signalstory"],
    developmentArguments("signalstory"),
  ]);
  assert.throws(
    () => registerDeepLinkSchemes(app, schemes, { isDefaultApp: true }),
    /needs an app path/,
  );
});

test("delivers a signalstory:// invite link to the native host like a legacy link", async () => {
  const host = fakeHost();
  const router = createDeepLinkRouter({ schemes, revealWindow() {} });
  const url = "signalstory://join?relay=wss%3A%2F%2Fcanary.example&code=abc";

  router.handleOpenUrl({ preventDefault() {} }, url);
  await router.setHost(host);

  assert.deepEqual(
    host.calls.map(([, payload]) => payload),
    [{ command: "handle_electron_deep_link", args: { url } }],
  );
});

test("never accepts the internal signalstory://app content origin as a deep link", async () => {
  // signalstory://app/ is the privileged scheme the renderer loads from. Sharing
  // the scheme with the OS deep link must not let it reach the native host.
  assert.equal(isDeepLinkUrl("signalstory://app/", schemes), false);
  assert.equal(isDeepLinkUrl("signalstory://app/index.html", schemes), false);
  assert.equal(isDeepLinkUrl("SIGNALSTORY://APP/index.html", schemes), false);
  assert.equal(isDeepLinkUrl("signalstory://application?x=1", schemes), true);

  const host = fakeHost();
  let reveals = 0;
  const router = createDeepLinkRouter({
    host,
    schemes,
    revealWindow: () => reveals++,
  });
  router.handleOpenUrl({ preventDefault() {} }, "signalstory://app/index.html");
  router.handleSecondInstance([
    "/Applications/Signal Story.app",
    "signalstory://app/",
  ]);
  router.handleInitialArgv(["signalstory://app/"]);
  await new Promise((resolve) => setImmediate(resolve));

  assert.deepEqual(host.calls, []);
});

test("forwards initial, open-url, and second-instance links through the host command", async () => {
  const host = fakeHost();
  let reveals = 0;
  const errors = [];
  const router = createDeepLinkRouter({
    schemes,
    revealWindow: () => reveals++,
    onError: (error) => errors.push(error),
  });

  router.handleInitialArgv([
    "/work/desktop/electron/main.mjs",
    "signalstory://message?channel=first&id=event-a",
  ]);
  const prevented = [];
  router.handleOpenUrl(
    { preventDefault: () => prevented.push(true) },
    "signalstory://connect?relay=wss%3A%2F%2Fcanary.example",
  );
  router.handleSecondInstance([
    "/Applications/Signal Story.app",
    "signalstory://message?channel=second&id=event-b",
  ]);

  await router.setHost(host);
  await new Promise((resolve) => setImmediate(resolve));

  assert.deepEqual(prevented, [true]);
  assert.deepEqual(
    host.calls.map(([, payload]) => payload),
    [
      {
        command: "handle_electron_deep_link",
        args: { url: "signalstory://message?channel=first&id=event-a" },
      },
      {
        command: "handle_electron_deep_link",
        args: { url: "signalstory://connect?relay=wss%3A%2F%2Fcanary.example" },
      },
      {
        command: "handle_electron_deep_link",
        args: { url: "signalstory://message?channel=second&id=event-b" },
      },
    ],
  );
  assert.equal(reveals, 3);
  assert.deepEqual(errors, []);
});

test("deduplicates a macOS open-url delivery that also arrived in initial argv", async () => {
  const host = fakeHost();
  const router = createDeepLinkRouter({ schemes, revealWindow() {} });
  const url = "signalstory://join?relay=wss%3A%2F%2Fcanary.example&code=abc";
  router.handleInitialArgv([url]);
  router.handleOpenUrl({ preventDefault() {} }, url);
  await router.setHost(host);

  assert.equal(host.calls.length, 1);
  assert.deepEqual(host.calls[0][1], {
    command: "handle_electron_deep_link",
    args: { url },
  });
});

test("does not queue the same deep link twice while the native host is starting", async () => {
  const host = fakeHost();
  let time = 0;
  const router = createDeepLinkRouter({
    schemes,
    revealWindow() {},
    now: () => time,
  });
  const url = "signalstory://message?channel=first&id=event-a";

  router.handleInitialArgv([url]);
  time = 2000;
  router.handleSecondInstance([url]);
  await router.setHost(host);

  assert.equal(host.calls.length, 1);
});

test("keeps a failed route pending so an explicit retry can deliver it", async () => {
  const failed = new Error("host disconnected");
  let shouldFail = true;
  const calls = [];
  const host = {
    request: async (...args) => {
      calls.push(args);
      if (shouldFail) throw failed;
    },
  };
  const errors = [];
  const router = createDeepLinkRouter({
    host,
    schemes,
    revealWindow() {},
    onError: (error) => errors.push(error),
  });
  const url = "signalstory://channel/01234567-89ab-cdef-0123-456789abcdef";

  router.handleOpenUrl({ preventDefault() {} }, url);
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(errors, [failed]);

  shouldFail = false;
  await router.retryPending();
  assert.equal(calls.length, 2);
});

test("signalstory auth links are accepted", () => {
  assert.equal(
    isDeepLinkUrl(`signalstory://auth?t=${"a".repeat(43)}`, ["signalstory"]),
    true,
  );
});

test("internal app origin is never a deep link", () => {
  assert.equal(
    isDeepLinkUrl("signalstory://app/index.html", ["signalstory"]),
    false,
  );
});

test("colony scheme is gone", () => {
  assert.deepEqual(deepLinkSchemesFromConfig(config), ["signalstory"]);
  assert.equal(isDeepLinkUrl("colony://join?code=b", schemes), false);
  assert.equal(isDeepLinkUrl("buzz://message?id=1", schemes), false);
});
