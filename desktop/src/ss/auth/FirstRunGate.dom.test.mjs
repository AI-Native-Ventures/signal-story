// P1-T12 (review finding I1): a signed-in admin whose computer has no computer row lands in the real five-step first run
// (P1-T14's FirstRunFlow), not a placeholder, and the gate lets the app through once the last step made the row.
// The relay, the native host and the sign-in key are plain fakes: nothing here touches a network, a disk or the key store.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
});
afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});
after(() => dom.window.close());

const host = {
  platform: "macos",
  appVersion: "1.4.2",
  homeDir: "/Users/ada",
  deviceName: "Ada's MacBook Pro",
  chooseFolder: async () => null,
  folderSize: async () => 1,
};

async function setup() {
  const { createElement, useSyncExternalStore } = await import("react");
  const rtl = await import("@testing-library/react");
  const { createSignInFlow } = await import("./signInFlow.ts");
  const { GateStages } = await import("./GateStages.tsx");

  // The relay: signed in; no computer row until `link` is called, then one (the integrator's GET /computers/this).
  let row = null;
  const calls = [];
  const flow = createSignInFlow({
    api: {
      requestLink: async () => ({ retryAfterSeconds: 30 }),
      exchange: async () => ({ adminId: "a1", role: "everything" }),
      me: async () => ({ id: "a1", name: "Ada M." }),
      thisComputer: async () => row,
    },
    deviceKey: { get: async () => null, signAuthToken: async () => "" },
    computerName: async () => "Studio Mac",
    platform: () => "macos",
    takeLink: async () => null,
    onLink: () => () => {},
    every: () => () => {},
    after: () => () => {},
  });
  const api = {
    link: async (input) => {
      calls.push(["link", input.name]);
      row = { id: "c1", name: input.name };
      return { id: "c1" };
    },
    heartbeat: async () => ({ heartbeatSeconds: 30 }),
    list: async () => ({ computers: [], agentsHaveHome: false }),
    rename: async () => {},
    getSetting: async () => 10,
    setHome: async () => {},
    saveSetting: async () => {},
  };
  const services = { api, host, signedInAs: "Ada M." };
  const finished = [];
  function Harness({ withServices = true }) {
    const state = useSyncExternalStore(flow.subscribe, flow.getState);
    return createElement(
      GateStages,
      {
        stage: state.stage,
        services: withServices ? services : undefined,
        pages: { signedOut: null, unreachable: null },
        onFirstRunDone: (done) => done.heartbeat.stop(),
        onFirstRunFinished: () => {
          finished.push(1);
          void flow.recheck();
        },
      },
      createElement("p", null, "the app"),
    );
  }
  return { createElement, rtl, flow, calls, finished, Harness };
}

test("first_run_gate: no computer row reaches step 2 of the real flow, and its first action makes the computer row", async () => {
  const t = await setup();
  await t.flow.start();
  assert.equal(t.flow.getState().stage, "first-run");
  const view = t.rtl.render(t.createElement(t.Harness));
  // The real flow: the five steps and the name field. Not the placeholder (a heading and nothing to press).
  assert.equal(view.container.querySelectorAll("ol > li").length, 5);
  assert.ok(view.container.textContent.includes("Ada M."));
  const name = t.rtl.screen.getByLabelText("Computer name");
  t.rtl.fireEvent.change(name, { target: { value: "Office Mac mini" } });
  t.rtl.fireEvent.click(t.rtl.screen.getByRole("button", { name: "Continue" }));
  await t.rtl.screen.findByText("Builds folder");
  assert.deepEqual(t.calls, [["link", "Office Mac mini"]]);
});

test("first_run_gate_done: when the last step is done the gate asks again, and the app is let through", async () => {
  const t = await setup();
  await t.flow.start();
  const view = t.rtl.render(t.createElement(t.Harness));
  t.rtl.fireEvent.click(t.rtl.screen.getByRole("button", { name: "Continue" }));
  await t.rtl.screen.findByText("Builds folder");
  t.rtl.fireEvent.click(t.rtl.screen.getByRole("button", { name: "Continue" }));
  await t.rtl.waitFor(() =>
    assert.notEqual(
      t.rtl.screen
        .getByRole("button", { name: "Continue" })
        .getAttribute("aria-disabled"),
      "true",
    ),
  );
  t.rtl.fireEvent.click(t.rtl.screen.getByRole("button", { name: "Continue" }));
  await t.rtl.waitFor(() =>
    assert.equal(t.rtl.screen.getAllByRole("listitem").length, 5),
  );
  t.rtl.fireEvent.click(t.rtl.screen.getByRole("button", { name: "Continue" }));
  await t.rtl.waitFor(() => assert.equal(t.finished.length, 1));
  await t.rtl.waitFor(() => assert.equal(t.flow.getState().stage, "signed-in"));
  assert.equal(view.container.textContent, "the app");
});

test("first_run_gate_waits: with no services yet, the gate says so in words (not a blank page) and the placeholder is gone", async () => {
  const t = await setup();
  await t.flow.start();
  const view = t.rtl.render(
    t.createElement(t.Harness, { withServices: false }),
  );
  assert.equal(
    view.container.querySelector("[data-testid='ss-first-run']"),
    null,
  );
  assert.ok(
    view.container.querySelector("[data-testid='ss-services-waiting']"),
  );
  assert.ok(
    view.container.textContent.includes("This computer is still being set up"),
  );
  assert.ok(
    view.container.textContent.includes(
      "Setup opens here once the computer link is ready.",
    ),
  );
  assert.equal(t.rtl.screen.queryAllByRole("button").length, 0);
});

test("first_run_heartbeat: the kept heartbeat has one owner, a second is stopped on arrival, and unmount stops it", async () => {
  const { keepFirstRun, stopFirstRun, heldFirstRun } = await import(
    "../shell/appServices.ts"
  );
  const beat = () => {
    const state = { stops: 0 };
    return {
      state,
      done: {
        computerId: "c1",
        home: true,
        heartbeat: {
          stop: () => {
            state.stops += 1;
          },
          beatNow: async () => {},
        },
      },
    };
  };
  stopFirstRun();
  const first = beat();
  const second = beat();
  keepFirstRun(first.done);
  assert.equal(heldFirstRun(), first.done);
  // A second first run does not replace the owner; its own loop is stopped so two never run.
  keepFirstRun(second.done);
  assert.equal(heldFirstRun(), first.done);
  assert.equal(first.state.stops, 0);
  assert.equal(second.state.stops, 1);
  // Handing over the same one again is a no-op.
  keepFirstRun(first.done);
  assert.equal(first.state.stops, 0);
  stopFirstRun();
  assert.equal(first.state.stops, 1);
  assert.equal(heldFirstRun(), undefined);
  stopFirstRun();
  assert.equal(first.state.stops, 1);
});
