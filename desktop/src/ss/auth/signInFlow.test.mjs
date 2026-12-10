// The sign-in decision, with a fake relay, a fake device key and a clock the test turns by hand.
import assert from "node:assert/strict";
import test from "node:test";
import { SsApiError } from "../api/client.ts";
import { DeviceKeyError } from "./deviceKey.ts";
import { createSignInFlow } from "./signInFlow.ts";

const TOKEN = "Ab3-_".repeat(9).slice(0, 43);
const PUBKEY = "ab".repeat(32);

function rig(overrides = {}) {
  const calls = [];
  const clock = { ticks: new Set() };
  let linkWaiting = null;
  let linkCallback = () => {};
  const api = {
    requestLink: async (email) => {
      calls.push(["requestLink", email]);
      return { retryAfterSeconds: 30 };
    },
    exchange: async (input) => {
      calls.push(["exchange", input]);
      return {
        adminId: "11111111-1111-1111-1111-111111111111",
        role: "everything",
      };
    },
    me: async () => {
      calls.push(["me"]);
      throw new SsApiError("not_signed_in", { status: 401 });
    },
    thisComputer: async () => {
      calls.push(["thisComputer"]);
      return null;
    },
    ...overrides.api,
  };
  const deviceKey = {
    get: async () => ({ publicKey: PUBKEY, storage: "system-keyring" }),
    signAuthToken: async (token) => {
      calls.push(["sign", token]);
      return "c".repeat(128);
    },
    ...overrides.deviceKey,
  };
  const flow = createSignInFlow({
    api,
    deviceKey,
    computerName: async () => "Studio Mac",
    platform: () => "macos",
    takeLink: async () => {
      const token = linkWaiting;
      linkWaiting = null;
      return token;
    },
    onLink: (callback) => {
      linkCallback = callback;
      return () => {
        linkCallback = () => {};
      };
    },
    every: (callback) => {
      const tick = { callback };
      clock.ticks.add(tick);
      return () => clock.ticks.delete(tick);
    },
    ...overrides.deps,
  });
  return {
    flow,
    calls,
    clock,
    /** A link arrives while the app is open. */
    arrive(token) {
      linkWaiting = token;
      linkCallback();
    },
    /** A link was waiting before the app looked. */
    preload(token) {
      linkWaiting = token;
    },
    tick(times = 1) {
      for (let i = 0; i < times; i += 1)
        for (const tick of [...clock.ticks]) tick.callback();
    },
  };
}

const settle = () => new Promise((resolve) => setImmediate(resolve));
const names = (calls) => calls.map((c) => c[0]);

test("a computer the relay does not know starts on the email form", async () => {
  const { flow } = rig();
  assert.equal(flow.getState().stage, "checking");
  await flow.start();
  assert.deepEqual(flow.getState(), {
    stage: "signed-out",
    vm: { state: "idle", email: "" },
  });
});

test("a computer that is signed in goes to the app when it has a computer row, to first run when it has none", async () => {
  const signedIn = { me: async () => ({ id: "1", role: "everything" }) };
  const known = rig({
    api: { ...signedIn, thisComputer: async () => ({ id: "c1", name: "Mac" }) },
  });
  await known.flow.start();
  assert.equal(known.flow.getState().stage, "signed-in");

  const fresh = rig({ api: signedIn });
  await fresh.flow.start();
  assert.equal(fresh.flow.getState().stage, "first-run");
});

test("a signed-out device and an unreachable relay both show the form, the second with its reason", async () => {
  const out = rig({
    api: {
      me: async () =>
        Promise.reject(new SsApiError("device_signed_out", { status: 401 })),
    },
  });
  await out.flow.start();
  assert.deepEqual(out.flow.getState().vm, { state: "idle", email: "" });

  const offline = rig({
    api: { me: async () => Promise.reject(new SsApiError("network_error")) },
  });
  await offline.flow.start();
  assert.equal(offline.flow.getState().stage, "signed-out");
  assert.match(offline.flow.getState().vm.error, /could not be reached/);
});

test("an unknown answer about this computer never counts as set up", async () => {
  const { flow } = rig({
    api: {
      me: async () => ({ id: "1", role: "everything" }),
      thisComputer: async () => Promise.reject(new SsApiError("network_error")),
    },
  });
  await flow.start();
  assert.equal(flow.getState().stage, "first-run");
});

test("submitting an address asks for a link and shows the sent card with a 30 second count", async () => {
  const { flow, calls } = rig();
  await flow.start();
  const pending = flow.submit("  ada@example.test ");
  assert.deepEqual(flow.getState().vm, {
    state: "sending",
    email: "ada@example.test",
  });
  await pending;
  assert.deepEqual(
    calls.filter((c) => c[0] === "requestLink"),
    [["requestLink", "ada@example.test"]],
  );
  assert.deepEqual(flow.getState().vm, {
    state: "sent",
    email: "ada@example.test",
    resendInSeconds: 30,
  });
});

test("a badly formed address is told so and nothing is sent", async () => {
  const { flow, calls } = rig();
  await flow.start();
  for (const bad of [
    "",
    "ada",
    "ada@",
    "@example.test",
    "ada@example",
    "a b@example.test",
  ]) {
    await flow.submit(bad);
    assert.equal(flow.getState().vm.state, "idle");
    assert.equal(flow.getState().vm.error, "Enter a valid email address.", bad);
  }
  assert.equal(names(calls).includes("requestLink"), false);
});

test("a refused request keeps the address and says why in plain words", async () => {
  const cases = [
    ["too_soon", /30 seconds/],
    ["too_many_links", /Too many links/],
    ["slow_down", /Too many requests/],
    ["network_error", /could not be reached/],
    ["weird", /Something went wrong/],
  ];
  for (const [code, pattern] of cases) {
    const { flow } = rig({
      api: {
        requestLink: async () =>
          Promise.reject(new SsApiError(code, { status: 429 })),
      },
    });
    await flow.start();
    await flow.submit("ada@example.test");
    const { vm } = flow.getState();
    assert.equal(vm.state, "idle");
    assert.equal(vm.email, "ada@example.test");
    assert.match(vm.error, pattern, code);
  }
});

test("the count goes down each second, then the box goes away and Send again works", async () => {
  const { flow, calls, tick } = rig();
  await flow.start();
  await flow.submit("ada@example.test");
  await flow.resend();
  assert.equal(
    calls.filter((c) => c[0] === "requestLink").length,
    1,
    "no resend while counting",
  );

  tick();
  assert.equal(flow.getState().vm.resendInSeconds, 29);
  tick(28);
  assert.equal(flow.getState().vm.resendInSeconds, 1);
  tick();
  assert.equal(flow.getState().vm.resendInSeconds, undefined);

  await flow.resend();
  assert.equal(calls.filter((c) => c[0] === "requestLink").length, 2);
  assert.equal(flow.getState().vm.resendInSeconds, 30);
});

test("Use a different email goes back to an empty form and stops the count", async () => {
  const { flow, clock } = rig();
  await flow.start();
  await flow.submit("ada@example.test");
  assert.equal(clock.ticks.size, 1);
  flow.differentEmail();
  assert.deepEqual(flow.getState().vm, { state: "idle", email: "" });
  assert.equal(clock.ticks.size, 0);
});

test("opening the link spends the token with the device's proof and goes to first run", async () => {
  const { flow, calls, arrive } = rig();
  await flow.start();
  await flow.submit("ada@example.test");
  arrive(TOKEN);
  await settle();
  const exchange = calls.find((c) => c[0] === "exchange")[1];
  assert.deepEqual(exchange, {
    token: TOKEN,
    devicePubkey: PUBKEY,
    deviceName: "Studio Mac",
    platform: "macos",
    signature: "c".repeat(128),
  });
  assert.deepEqual(
    calls.find((c) => c[0] === "sign"),
    ["sign", TOKEN],
  );
  assert.equal(flow.getState().stage, "first-run");
});

test("after the exchange a computer with a row goes straight to the app", async () => {
  const { flow, arrive } = rig({
    api: { thisComputer: async () => ({ id: "c1", name: "Mac" }) },
  });
  await flow.start();
  arrive(TOKEN);
  await settle();
  assert.equal(flow.getState().stage, "signed-in");
});

test("a link the app was opened with is spent once the first check says signed out", async () => {
  const { flow, calls, preload } = rig();
  preload(TOKEN);
  await flow.start();
  assert.equal(flow.getState().stage, "first-run");
  assert.equal(calls.filter((c) => c[0] === "exchange").length, 1);
  assert.deepEqual(
    names(calls).slice(0, 2),
    ["me", "sign"],
    "the check comes first",
  );
});

test("a link that is already used or expired shows the expired card, and a new link goes back to the form", async () => {
  const { flow, arrive } = rig({
    api: {
      exchange: async () =>
        Promise.reject(new SsApiError("link_used_or_expired", { status: 401 })),
    },
  });
  await flow.start();
  await flow.submit("ada@example.test");
  arrive(TOKEN);
  await settle();
  assert.deepEqual(flow.getState().vm, {
    state: "expired",
    email: "ada@example.test",
  });
  flow.newLink();
  assert.deepEqual(flow.getState().vm, {
    state: "idle",
    email: "ada@example.test",
  });
});

test("a computer already signed in as someone else, and a lost key, are said in words", async () => {
  const inUse = rig({
    api: {
      exchange: async () =>
        Promise.reject(new SsApiError("device_in_use", { status: 409 })),
    },
  });
  await inUse.flow.start();
  inUse.arrive(TOKEN);
  await settle();
  assert.equal(inUse.flow.getState().vm.state, "idle");
  assert.match(
    inUse.flow.getState().vm.error,
    /already signed in as someone else/,
  );

  const lost = rig({
    deviceKey: {
      get: async () =>
        Promise.reject(new DeviceKeyError("needs_recovery", "x")),
    },
  });
  await lost.flow.start();
  lost.arrive(TOKEN);
  await settle();
  assert.match(lost.flow.getState().vm.error, /key is not available/);
  assert.equal(names(lost.calls).includes("exchange"), false);
});

test("the same link twice spends the token once", async () => {
  let release;
  const gate = new Promise((resolve) => (release = resolve));
  const { flow, calls, arrive } = rig({
    api: {
      exchange: async (input) => {
        calls.push(["exchange", input]);
        await gate;
        return { adminId: "a", role: "everything" };
      },
    },
  });
  await flow.start();
  arrive(TOKEN);
  await settle();
  arrive(TOKEN);
  await settle();
  release();
  await settle();
  assert.equal(calls.filter((c) => c[0] === "exchange").length, 1);
});

test("a link is ignored, and not kept, by a computer that is already signed in", async () => {
  const { flow, calls, arrive } = rig({
    api: {
      me: async () => ({ id: "1", role: "everything" }),
      thisComputer: async () => ({ id: "c", name: "Mac" }),
    },
  });
  await flow.start();
  arrive(TOKEN);
  await settle();
  assert.equal(flow.getState().stage, "signed-in");
  assert.equal(names(calls).includes("exchange"), false);
});

test("anything that is not token-shaped is ignored", async () => {
  const { flow, calls, arrive } = rig();
  await flow.start();
  for (const bad of ["", "short", "x".repeat(44), `${"a".repeat(42)}!`]) {
    arrive(bad);
    await settle();
  }
  assert.equal(names(calls).includes("exchange"), false);
  assert.equal(flow.getState().stage, "signed-out");
});

test("dispose stops the count and the link listener", async () => {
  const { flow, clock, arrive, calls } = rig();
  await flow.start();
  await flow.submit("ada@example.test");
  assert.equal(clock.ticks.size, 1);
  flow.dispose();
  assert.equal(clock.ticks.size, 0);
  arrive(TOKEN);
  await settle();
  assert.equal(names(calls).includes("exchange"), false);
});
