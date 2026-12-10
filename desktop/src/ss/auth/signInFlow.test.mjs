// The sign-in decision, with a fake relay, a fake device key and a clock the test turns by hand.
import assert from "node:assert/strict";
import test from "node:test";
import { SsApiError } from "../api/client.ts";
import { DeviceKeyError } from "./deviceKey.ts";
import { RETRY_WAITS_MS, createSignInFlow } from "./signInFlow.ts";

const TOKEN = "Ab3-_".repeat(9).slice(0, 43);
const PUBKEY = "ab".repeat(32);

function rig(overrides = {}) {
  const calls = [];
  const clock = { ticks: new Set(), waits: [] };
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
  // Calls to an overridden me() and thisComputer() are recorded too.
  for (const name of ["me", "thisComputer"]) {
    if (overrides.api?.[name]) {
      const inner = overrides.api[name];
      api[name] = async (...args) => {
        calls.push([name]);
        return inner(...args);
      };
    }
  }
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
    after: (callback, ms) => {
      const wait = { callback, ms };
      clock.waits.push(wait);
      return () => {
        clock.waits = clock.waits.filter((w) => w !== wait);
      };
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
    /** The retry waits still pending. */
    waits: () => clock.waits,
    /** The oldest pending retry wait runs (the clock turned past it). Returns how long it was. */
    elapse() {
      const wait = clock.waits.shift();
      assert.ok(wait, "no retry wait is pending");
      wait.callback();
      return wait.ms;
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

test("a definite signed-out answer shows the form", async () => {
  for (const code of ["not_signed_in", "device_signed_out"]) {
    const out = rig({
      api: {
        me: async () => Promise.reject(new SsApiError(code, { status: 401 })),
      },
    });
    await out.flow.start();
    assert.deepEqual(out.flow.getState(), {
      stage: "signed-out",
      vm: { state: "idle", email: "" },
    });
  }
});

test("a relay that cannot be reached is not 'signed out': the unreachable page, then a retry that finds the truth", async () => {
  let failing = true;
  const { flow, calls, elapse } = rig({
    api: {
      me: async () => {
        if (failing) throw new SsApiError("network_error");
        return { id: "1", role: "everything" };
      },
      thisComputer: async () => ({ id: "c1", name: "Mac" }),
    },
  });
  await flow.start();
  assert.equal(flow.getState().stage, "unreachable");
  assert.deepEqual(flow.getState().retry, {
    problem: "offline",
    phase: "waiting",
  });
  failing = false;
  elapse();
  await settle();
  assert.equal(
    flow.getState().stage,
    "signed-in",
    "a signed-in admin is not stranded by one blip",
  );
  assert.equal(calls.filter((c) => c[0] === "me").length, 2);
});

test("a timeout, a 500 and a 503 are 'could not find out' too, each with its own reason", async () => {
  const cases = [
    [new SsApiError("timeout"), "offline"],
    [new SsApiError("unavailable", { status: 500 }), "server"],
    [new SsApiError("internal", { status: 503 }), "server"],
  ];
  for (const [error, problem] of cases) {
    const { flow } = rig({ api: { me: async () => Promise.reject(error) } });
    await flow.start();
    assert.equal(flow.getState().stage, "unreachable", error.code);
    assert.equal(flow.getState().retry.problem, problem, error.code);
  }
});

test("a computer that cannot be looked up is not 'not set up': unreachable, and first run only on a definite no row", async () => {
  const signedIn = { me: async () => ({ id: "1", role: "everything" }) };
  const blip = rig({
    api: {
      ...signedIn,
      thisComputer: async () => Promise.reject(new SsApiError("network_error")),
    },
  });
  await blip.flow.start();
  assert.equal(blip.flow.getState().stage, "unreachable");

  const broken = rig({
    api: {
      ...signedIn,
      thisComputer: async () =>
        Promise.reject(new SsApiError("unavailable", { status: 502 })),
    },
  });
  await broken.flow.start();
  assert.equal(broken.flow.getState().stage, "unreachable");

  // The client turns a definite 404 into null: that is the only way to first run.
  const none = rig({ api: { ...signedIn, thisComputer: async () => null } });
  await none.flow.start();
  assert.equal(none.flow.getState().stage, "first-run");

  // The computer lookup finding the device signed out goes to Sign in.
  const out = rig({
    api: {
      ...signedIn,
      thisComputer: async () =>
        Promise.reject(new SsApiError("device_signed_out", { status: 401 })),
    },
  });
  await out.flow.start();
  assert.equal(out.flow.getState().stage, "signed-out");
});

test("an answer that is neither definite nor a network failure stops at once and offers Try again", async () => {
  let answer = new SsApiError("invalid_response", { status: 200 });
  const { flow, waits, calls } = rig({
    api: {
      me: async () => {
        if (answer) throw answer;
        return { id: "1", role: "everything" };
      },
      thisComputer: async () => ({ id: "c1", name: "Mac" }),
    },
  });
  await flow.start();
  assert.deepEqual(flow.getState().retry, {
    problem: "other",
    phase: "stopped",
  });
  assert.equal(
    waits().length,
    0,
    "no automatic retry for an answer retrying cannot change",
  );
  answer = null;
  await flow.tryAgain();
  assert.equal(flow.getState().stage, "signed-in");
  assert.equal(calls.filter((c) => c[0] === "me").length, 2);
});

test("the automatic retries are bounded: four, with a growing wait, then a stop that says so", async () => {
  const { flow, calls, elapse, waits } = rig({
    api: { me: async () => Promise.reject(new SsApiError("network_error")) },
  });
  await flow.start();
  const waited = [];
  for (let i = 0; i < RETRY_WAITS_MS.length; i += 1) {
    assert.equal(flow.getState().retry.phase, "waiting");
    waited.push(elapse());
    await settle();
  }
  assert.deepEqual(waited, RETRY_WAITS_MS);
  assert.ok(
    waited.every((ms, i) => i === 0 || ms > waited[i - 1]),
    "each wait is longer than the one before",
  );
  assert.deepEqual(flow.getState().retry, {
    problem: "offline",
    phase: "stopped",
  });
  assert.equal(waits().length, 0, "nothing is scheduled once it has stopped");
  assert.equal(
    calls.filter((c) => c[0] === "me").length,
    1 + RETRY_WAITS_MS.length,
    "the first try plus the four automatic ones",
  );
});

test("Try again after the stop asks again, and starts a fresh run of retries if it fails again", async () => {
  let up = false;
  const { flow, calls, elapse, waits } = rig({
    api: {
      me: async () => {
        if (!up) throw new SsApiError("timeout");
        return { id: "1", role: "everything" };
      },
      thisComputer: async () => ({ id: "c1", name: "Mac" }),
    },
  });
  await flow.start();
  for (let i = 0; i < RETRY_WAITS_MS.length; i += 1) {
    elapse();
    await settle();
  }
  assert.equal(flow.getState().retry.phase, "stopped");

  await flow.tryAgain();
  assert.equal(flow.getState().stage, "unreachable");
  assert.equal(
    flow.getState().retry.phase,
    "waiting",
    "a fresh run of retries",
  );
  assert.equal(waits().length, 1);

  up = true;
  await flow.tryAgain();
  assert.equal(flow.getState().stage, "signed-in");
  assert.equal(waits().length, 0, "the pending wait was cancelled");
  assert.equal(calls.filter((c) => c[0] === "me").length, 1 + 4 + 1 + 1);
});

test("Try again is ignored when nothing is unreachable", async () => {
  const { flow, calls } = rig();
  await flow.start();
  const before = calls.length;
  await flow.tryAgain();
  assert.equal(calls.length, before);
  assert.equal(flow.getState().stage, "signed-out");
});

test("a network failure during the exchange keeps the link, and Try again finishes the sign-in", async () => {
  let exchanges = 0;
  const { flow, calls, arrive, elapse } = rig({
    api: {
      exchange: async (input) => {
        calls.push(["exchange", input]);
        exchanges += 1;
        if (exchanges === 1) throw new SsApiError("network_error");
        return { adminId: "a", role: "everything" };
      },
    },
  });
  await flow.start();
  await flow.submit("ada@example.test");
  arrive(TOKEN);
  await settle();
  assert.equal(flow.getState().stage, "unreachable");

  elapse();
  await settle();
  assert.equal(flow.getState().stage, "first-run");
  const spent = calls.filter((c) => c[0] === "exchange").map((c) => c[1].token);
  assert.deepEqual(
    spent,
    [TOKEN, TOKEN],
    "the same link, still valid, was spent again",
  );
});

test("if the first exchange went through and only the answer was lost, the retry finds the computer signed in and does not spend the link again", async () => {
  let signedIn = false;
  const { flow, calls, arrive, elapse } = rig({
    api: {
      me: async () => {
        if (!signedIn) throw new SsApiError("not_signed_in", { status: 401 });
        return { id: "1", role: "everything" };
      },
      exchange: async (input) => {
        calls.push(["exchange", input]);
        signedIn = true;
        throw new SsApiError("timeout");
      },
      thisComputer: async () => ({ id: "c1", name: "Mac" }),
    },
  });
  await flow.start();
  arrive(TOKEN);
  await settle();
  assert.equal(flow.getState().stage, "unreachable");
  elapse();
  await settle();
  assert.equal(flow.getState().stage, "signed-in");
  assert.equal(calls.filter((c) => c[0] === "exchange").length, 1);
});

test("a retry of a held link that the relay now calls used shows the expired card with the address kept", async () => {
  let exchanges = 0;
  const { flow, arrive, elapse } = rig({
    api: {
      exchange: async () => {
        exchanges += 1;
        if (exchanges === 1) throw new SsApiError("network_error");
        throw new SsApiError("link_used_or_expired", { status: 401 });
      },
    },
  });
  await flow.start();
  await flow.submit("ada@example.test");
  arrive(TOKEN);
  await settle();
  elapse();
  await settle();
  assert.deepEqual(flow.getState().vm, {
    state: "expired",
    email: "ada@example.test",
  });
});

test("a link that arrives while the relay is unreachable is held and spent once the computer is found signed out", async () => {
  let up = false;
  const { flow, calls, preload, arrive, elapse } = rig({
    api: {
      me: async () => {
        if (!up) throw new SsApiError("network_error");
        throw new SsApiError("not_signed_in", { status: 401 });
      },
    },
  });
  await flow.start();
  assert.equal(flow.getState().stage, "unreachable");
  arrive(TOKEN);
  await settle();
  assert.equal(
    names(calls).includes("exchange"),
    false,
    "not spent while unknown",
  );
  up = true;
  elapse();
  await settle();
  assert.equal(calls.filter((c) => c[0] === "exchange").length, 1);
  assert.equal(flow.getState().stage, "first-run");
  void preload;
});

test("a held link is dropped, not spent, when the retry finds the computer already signed in", async () => {
  let up = false;
  const { flow, calls, arrive, elapse } = rig({
    api: {
      me: async () => {
        if (!up) throw new SsApiError("network_error");
        return { id: "1", role: "everything" };
      },
      thisComputer: async () => ({ id: "c1", name: "Mac" }),
    },
  });
  await flow.start();
  arrive(TOKEN);
  await settle();
  up = true;
  elapse();
  await settle();
  assert.equal(flow.getState().stage, "signed-in");
  assert.equal(names(calls).includes("exchange"), false);
});

test("a bad signature is not shown as an expired link", async () => {
  const { flow, arrive } = rig({
    api: {
      exchange: async () =>
        Promise.reject(new SsApiError("bad_signature", { status: 401 })),
    },
  });
  await flow.start();
  arrive(TOKEN);
  await settle();
  assert.equal(flow.getState().vm.state, "idle");
  assert.match(flow.getState().vm.error, /Something went wrong/);
});

test("a server error gets its own words, not 'could not be reached'", async () => {
  const { flow } = rig({
    api: {
      requestLink: async () =>
        Promise.reject(new SsApiError("unavailable", { status: 502 })),
    },
  });
  await flow.start();
  await flow.submit("ada@example.test");
  assert.match(flow.getState().vm.error, /having trouble/);
  assert.doesNotMatch(flow.getState().vm.error, /could not be reached/);
});

test("the retries are bounded on the exchange path too: me says signed out, the exchange keeps failing, the POSTs stop at the cap", async () => {
  for (const failure of [
    new SsApiError("network_error"),
    new SsApiError("unavailable", { status: 503 }),
  ]) {
    const { flow, calls, arrive, elapse, waits } = rig({
      api: {
        exchange: async (input) => {
          calls.push(["exchange", input]);
          throw failure;
        },
      },
    });
    await flow.start();
    arrive(TOKEN);
    await settle();
    let turns = 0;
    while (waits().length > 0) {
      assert.ok(turns < 50, "the retry never stops");
      elapse();
      turns += 1;
      await settle();
    }
    assert.equal(flow.getState().stage, "unreachable", failure.code);
    assert.equal(flow.getState().retry.phase, "stopped", failure.code);
    // The first try, plus one per automatic retry, and no more.
    assert.equal(
      calls.filter((c) => c[0] === "exchange").length,
      1 + RETRY_WAITS_MS.length,
      failure.code,
    );
    assert.equal(turns, RETRY_WAITS_MS.length);

    // Try again is the person's call: one more run of the same size.
    await flow.tryAgain();
    while (waits().length > 0) {
      elapse();
      await settle();
    }
    assert.equal(
      calls.filter((c) => c[0] === "exchange").length,
      1 + RETRY_WAITS_MS.length + 1 + RETRY_WAITS_MS.length,
      failure.code,
    );
  }
});

test("the same bound holds when the link was held while the check was failing", async () => {
  let up = false;
  const { flow, calls, arrive, elapse, waits } = rig({
    api: {
      me: async () => {
        if (!up) throw new SsApiError("network_error");
        throw new SsApiError("not_signed_in", { status: 401 });
      },
      exchange: async (input) => {
        calls.push(["exchange", input]);
        throw new SsApiError("unavailable", { status: 503 });
      },
    },
  });
  await flow.start();
  arrive(TOKEN);
  await settle();
  up = true;
  let turns = 0;
  while (waits().length > 0) {
    assert.ok(turns < 50, "the retry never stops");
    elapse();
    turns += 1;
    await settle();
  }
  assert.equal(flow.getState().retry.phase, "stopped");
  assert.ok(
    calls.filter((c) => c[0] === "exchange").length <=
      1 + RETRY_WAITS_MS.length,
  );
});

test("dispose drops a held link and the step that would spend it", async () => {
  const { flow, calls, arrive } = rig({
    api: { me: async () => Promise.reject(new SsApiError("network_error")) },
  });
  await flow.start();
  arrive(TOKEN);
  await settle();
  flow.dispose();
  await flow.tryAgain();
  assert.equal(calls.filter((c) => c[0] === "exchange").length, 0);
  assert.equal(calls.filter((c) => c[0] === "me").length, 1);
});

test("dispose cancels a pending retry", async () => {
  const { flow, calls, waits } = rig({
    api: { me: async () => Promise.reject(new SsApiError("network_error")) },
  });
  await flow.start();
  assert.equal(waits().length, 1);
  flow.dispose();
  assert.equal(waits().length, 0);
  assert.equal(calls.filter((c) => c[0] === "me").length, 1);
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
