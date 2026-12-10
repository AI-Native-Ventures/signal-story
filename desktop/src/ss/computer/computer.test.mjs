// P1-T14: the computer code that needs no DOM: the heartbeat loop, the builds folder, the list-to-view-model mapping and
// the first run's five steps driven through the controller with a fake API and a fake native host. No network, no disk,
// no key store: every seam is a plain object, and the timers are a fake clock.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { afterEach, test } from "node:test";
import {
  defaultBuildsFolder,
  displayBuildsFolder,
  formatBytes,
  readBuildsFolder,
  resolveBuildsFolder,
} from "./buildsFolder.ts";
import { AGENT_ORDER, toComputerVm } from "./computerVm.ts";
import { createFirstRunController } from "./firstRun.ts";
import { startHeartbeat } from "./heartbeat.ts";
import { ComputerApiError } from "./types.ts";

/** A clock the test moves by hand: `run()` fires the one pending timer and reports the wait it was set with. */
function fakeTimers() {
  let pending;
  return {
    setTimeout(fn, ms) {
      pending = { fn, ms };
      return pending;
    },
    clearTimeout(handle) {
      if (pending === handle) pending = undefined;
    },
    get waitMs() {
      return pending?.ms;
    },
    async run() {
      const p = pending;
      pending = undefined;
      p.fn();
      await new Promise((r) => setImmediate(r));
    },
  };
}
const settle = () => new Promise((r) => setImmediate(r));

const host = (over = {}) => ({
  platform: "macos",
  appVersion: "1.4.2",
  homeDir: "/Users/ada",
  deviceName: "Ada's MacBook Pro",
  chooseFolder: async () => null,
  folderSize: async () => 3_100_000_000,
  ...over,
});

// ---------- builds folder ----------

test("default_builds_folder: ~/SignalStory/builds on macOS, %USERPROFILE%\\SignalStory\\builds on Windows", () => {
  assert.equal(defaultBuildsFolder("macos"), "~/SignalStory/builds");
  assert.equal(
    defaultBuildsFolder("windows"),
    "%USERPROFILE%\\SignalStory\\builds",
  );
});

test("builds_folder_resolves_and_shortens_the_home_folder", () => {
  assert.equal(
    resolveBuildsFolder("~/SignalStory/builds", "macos", "/Users/ada/"),
    "/Users/ada/SignalStory/builds",
  );
  assert.equal(
    resolveBuildsFolder(
      "%USERPROFILE%\\SignalStory\\builds",
      "windows",
      "C:\\Users\\ada",
    ),
    "C:\\Users\\ada\\SignalStory\\builds",
  );
  assert.equal(
    resolveBuildsFolder("/Volumes/Work/builds", "macos", "/Users/ada"),
    "/Volumes/Work/builds",
  );
  assert.equal(
    displayBuildsFolder("/Users/ada/Sites", "macos", "/Users/ada"),
    "~/Sites",
  );
  assert.equal(
    displayBuildsFolder("/Volumes/Work", "macos", "/Users/ada"),
    "/Volumes/Work",
  );
  assert.equal(
    displayBuildsFolder("C:\\Users\\ada\\Sites", "windows", "C:\\Users\\ada"),
    "%USERPROFILE%\\Sites",
  );
});

test("builds_folder_size_is_counted_by_the_native_host_and_never_stops_the_run", async () => {
  const seen = [];
  const ok = await readBuildsFolder(
    host({
      folderSize: async (p) => {
        seen.push(p);
        return 3_100_000_000;
      },
    }),
    "~/SignalStory/builds",
  );
  assert.deepEqual(seen, ["/Users/ada/SignalStory/builds"]);
  assert.deepEqual(ok, {
    folder: "~/SignalStory/builds",
    bytes: 3_100_000_000,
  });
  const unreadable = await readBuildsFolder(
    host({
      folderSize: async () => {
        throw new Error("no such folder");
      },
    }),
    "~/x",
  );
  assert.equal(unreadable.bytes, 0);
  await assert.rejects(readBuildsFolder(host(), "x".repeat(1025)));
  assert.equal(formatBytes(3_100_000_000), "3.1 GB");
  assert.equal(formatBytes(480_000_000), "480 MB");
  assert.equal(formatBytes(-1), "0 B");
});

// ---------- heartbeat ----------

test("heartbeat_cadence_follows_the_answer_and_is_clamped", async () => {
  const timers = fakeTimers();
  const bodies = [];
  const answers = [30, 5, 999];
  const beat = startHeartbeat({
    api: {
      heartbeat: async (id, body) => {
        bodies.push({ id, body });
        return { heartbeatSeconds: answers.shift() };
      },
    },
    host: host(),
    computerId: "c1",
    folder: () => "~/SignalStory/builds",
    timers,
  });
  await settle();
  assert.equal(bodies.length, 1, "the first beat is sent at once");
  assert.deepEqual(bodies[0].body, {
    appVersion: "1.4.2",
    buildsFolder: "~/SignalStory/builds",
    buildsFolderBytes: 3_100_000_000,
  });
  assert.equal(timers.waitMs, 30_000);
  await timers.run();
  assert.equal(
    timers.waitMs,
    10_000,
    "an answer under 10 seconds is raised to 10",
  );
  await timers.run();
  assert.equal(
    timers.waitMs,
    120_000,
    "an answer over 120 seconds is lowered to 120",
  );
  beat.stop();
  assert.equal(timers.waitMs, undefined, "stop cancels the pending beat");
});

test("heartbeat_failure_retries_with_a_growing_wait_and_recovers", async () => {
  const timers = fakeTimers();
  let fail = 3;
  const errors = [];
  const beat = startHeartbeat({
    api: {
      heartbeat: async () => {
        if (fail-- > 0) throw new Error("network down");
        return { heartbeatSeconds: 30 };
      },
    },
    host: host(),
    computerId: "c1",
    folder: () => "~/SignalStory/builds",
    onError: (e) => errors.push(e),
    timers,
  });
  await settle();
  assert.equal(timers.waitMs, 5_000);
  await timers.run();
  assert.equal(timers.waitMs, 10_000);
  await timers.run();
  assert.equal(timers.waitMs, 20_000);
  await timers.run();
  assert.equal(timers.waitMs, 30_000, "a good beat goes back to the cadence");
  assert.equal(errors.length, 3);
  beat.stop();
});

test("heartbeat_signed_out_stops_for_good", async () => {
  const timers = fakeTimers();
  let signedOut = 0;
  startHeartbeat({
    api: {
      heartbeat: async () => {
        throw new ComputerApiError(401, "device_signed_out", "Signed out");
      },
    },
    host: host(),
    computerId: "c1",
    folder: () => "~/x",
    onSignedOut: () => {
      signedOut += 1;
    },
    timers,
  });
  await settle();
  assert.equal(signedOut, 1);
  assert.equal(
    timers.waitMs,
    undefined,
    "no retry is scheduled after a sign-out",
  );
});

test("heartbeat_sends_one_beat_at_a_time_and_the_ai_check_rides_along", async () => {
  const timers = fakeTimers();
  let calls = 0;
  let release;
  const gate = new Promise((r) => {
    release = r;
  });
  const ai = {
    runner: "claude_code",
    signedIn: true,
    testOk: true,
    checkedAt: "2026-12-10T08:00:00Z",
    detail: "ok",
  };
  const bodies = [];
  const beat = startHeartbeat({
    api: {
      heartbeat: async (_id, body) => {
        calls += 1;
        bodies.push(body);
        await gate;
        return { heartbeatSeconds: 30 };
      },
    },
    host: host({ checkAi: async () => ai }),
    computerId: "c1",
    folder: () => "~/x",
    timers,
  });
  await settle();
  const second = beat.beatNow();
  await settle();
  assert.equal(
    calls,
    1,
    "beatNow joins the beat in flight instead of sending another",
  );
  release();
  await second;
  assert.deepEqual(bodies[0].ai, ai);
  beat.stop();
});

// ---------- view model ----------

const record = (over = {}) => ({
  id: "c1",
  name: "Office Mac mini",
  platform: "macos",
  appVersion: "1.4.2",
  buildsFolder: "~/SignalStory/builds",
  buildsFolderBytes: 3_100_000_000,
  lastHeartbeatAt: "2026-12-10T08:00:00Z",
  linkedAt: "2026-12-01T08:00:00Z",
  online: true,
  role: "home",
  agents: [
    "scout",
    "designer",
    "publisher",
    "messenger",
    "support",
    "success",
    "bookkeeper",
  ],
  ai: null,
  thisComputer: false,
  jobsWaiting: 0,
  ...over,
});

test("computer_vm_home_and_standing_by_and_where_each_agent_runs", () => {
  const vm = toComputerVm({
    response: {
      agentsHaveHome: true,
      computers: [
        record(),
        record({
          id: "c2",
          name: "Ada's MacBook Pro",
          role: "standing_by",
          agents: [],
          thisComputer: true,
        }),
      ],
    },
    takeoverMinutes: 10,
    preferences: {
      keepAwake: true,
      openAtStart: true,
      pluggedInOnly: false,
      offHours: 12,
    },
  });
  assert.deepEqual(
    vm.computers.map((c) => [c.name, c.status, c.note, c.agents]),
    [
      ["Office Mac mini", "working", "", "All seven"],
      [
        "Ada's MacBook Pro",
        "standing-by",
        "This one",
        "Takes over if the office one stops",
      ],
    ],
  );
  assert.equal(vm.here.name, "Ada's MacBook Pro");
  assert.equal(vm.here.buildsFolder, "~/SignalStory/builds, 3.1 GB");
  assert.equal(vm.agents.length, 7);
  assert.ok(vm.agents.every((a) => a.runsOn === "Office Mac mini"));
  assert.deepEqual(
    vm.agents.map((a) => a.agent),
    [
      "scout",
      "designer",
      "publisher",
      "messenger",
      "support",
      "success",
      "bookkeeper",
    ],
  );
});

test("computer_vm_offline_home_and_not_set_up", () => {
  const offline = toComputerVm({
    response: {
      agentsHaveHome: true,
      computers: [record({ online: false, thisComputer: true })],
    },
    takeoverMinutes: 10,
    preferences: {
      keepAwake: true,
      openAtStart: true,
      pluggedInOnly: false,
      offHours: 12,
    },
  });
  assert.equal(offline.computers[0].status, "offline");
  assert.equal(offline.here.online, false);
  const none = toComputerVm({
    response: { agentsHaveHome: false, computers: [record()] },
    takeoverMinutes: 10,
    preferences: {
      keepAwake: true,
      openAtStart: true,
      pluggedInOnly: false,
      offHours: 12,
    },
  });
  assert.equal(
    none,
    undefined,
    "a device that is not a computer yet has no screen of its own",
  );
});

// ---------- the first run ----------

function fakeApi(over = {}) {
  const calls = [];
  return {
    calls,
    link: async (input) => {
      calls.push(["link", input]);
      return { id: "c1" };
    },
    heartbeat: async (id, body) => {
      calls.push(["heartbeat", id, body]);
      return { heartbeatSeconds: 30 };
    },
    list: async () => ({ computers: [], agentsHaveHome: false }),
    rename: async () => {},
    getSetting: async () => 10,
    setHome: async (id) => {
      calls.push(["setHome", id]);
    },
    saveSetting: async () => {},
    ...over,
  };
}

// A test that fails half way must not leave a real heartbeat timer running, or the test process never exits.
const started = [];
afterEach(() => {
  for (const controller of started.splice(0)) controller.dispose();
});

const flow = (api, h = host(), done = []) => {
  const controller = createFirstRunController({
    api,
    host: h,
    signedInAs: "Ada M.",
    onDone: (d) => done.push(d),
  });
  started.push(controller);
  return controller;
};

test("first_run_five_steps_end_with_the_agents_here", async () => {
  const api = fakeApi();
  const done = [];
  let picked = 0;
  const c = flow(
    api,
    host({
      chooseFolder: async (start) => {
        picked += 1;
        assert.equal(start, "/Users/ada/SignalStory/builds");
        return "/Users/ada/Sites/builds";
      },
    }),
    done,
  );
  assert.deepEqual(c.getViewModel(), {
    signedInAs: "Ada M.",
    step: 2,
    computerName: "Ada's MacBook Pro",
    buildsFolder: "~/SignalStory/builds",
  });
  await c.onContinue({ step: 2, computerName: "  Office Mac mini " });
  assert.equal(c.getViewModel().step, 3);
  assert.deepEqual(api.calls[0], [
    "link",
    { name: "Office Mac mini", platform: "macos", appVersion: "1.4.2" },
  ]);
  await c.onChooseFolder();
  assert.equal(picked, 1, "step 3 opens the native folder picker");
  assert.equal(c.getViewModel().buildsFolder, "~/Sites/builds");
  await c.onContinue({ step: 3 });
  const beat = api.calls.find((x) => x[0] === "heartbeat");
  assert.deepEqual(beat.slice(1), [
    "c1",
    {
      appVersion: "1.4.2",
      buildsFolder: "~/Sites/builds",
      buildsFolderBytes: 3_100_000_000,
    },
  ]);
  await settle();
  assert.equal(c.getViewModel().step, 4);
  assert.equal(
    c.getViewModel().connections.state,
    "ok",
    "no connection check exists yet, so the step passes",
  );
  await c.onContinue({ step: 4 });
  assert.equal(c.getViewModel().step, 5);
  await c.onContinue({ step: 5 });
  assert.equal(done.length, 1);
  assert.equal(done[0].computerId, "c1");
  assert.equal(done[0].home, true);
  assert.deepEqual(api.calls.at(-1), ["setHome", "c1"]);
  done[0].heartbeat.stop();
});

test("first_run_second_computer_stands_by_when_the_agents_have_a_home", async () => {
  const done = [];
  const c = flow(
    fakeApi({
      setHome: async () => {
        throw new ComputerApiError(409, "agents_have_a_home", "taken");
      },
    }),
    host(),
    done,
  );
  await c.onContinue({ step: 2, computerName: "Spare" });
  await c.onContinue({ step: 3 });
  await settle();
  await c.onContinue({ step: 4 });
  await c.onContinue({ step: 5 });
  assert.equal(done.length, 1);
  assert.equal(
    done[0].home,
    false,
    "a 409 is not an error: this computer is the spare",
  );
  assert.equal(c.getViewModel().error, undefined);
  done[0].heartbeat.stop();
});

test("first_run_a_failed_call_stays_on_its_step_with_a_message", async () => {
  const c = flow(
    fakeApi({
      link: async () => {
        throw new ComputerApiError(500, "internal", "boom");
      },
    }),
  );
  await c.onContinue({ step: 2, computerName: "Spare" });
  const vm = c.getViewModel();
  assert.equal(vm.step, 2);
  assert.equal(vm.busy, false);
  assert.equal(vm.error, "We could not link this computer. Try again.");
  // An empty or over-long name is never sent.
  const calls = [];
  const d = flow(
    fakeApi({
      link: async (i) => {
        calls.push(i);
        return { id: "x" };
      },
    }),
  );
  await d.onContinue({ step: 2, computerName: "   " });
  await d.onContinue({ step: 2, computerName: "x".repeat(101) });
  assert.equal(calls.length, 0);
});

test("first_run_a_connection_problem_blocks_step_4_until_it_is_fixed", async () => {
  let problem = true;
  const c = flow(
    fakeApi({
      checkConnections: async () =>
        problem
          ? {
              problem: {
                name: "WhatsApp Business",
                message: "We could not reach WhatsApp Business.",
              },
            }
          : {},
    }),
  );
  await c.onContinue({ step: 2, computerName: "Spare" });
  await c.onContinue({ step: 3 });
  await settle();
  assert.equal(c.getViewModel().connections.state, "problem");
  assert.equal(c.getViewModel().connections.problem.name, "WhatsApp Business");
  await c.onContinue({ step: 4 });
  assert.equal(
    c.getViewModel().step,
    4,
    "Continue does nothing while a connection needs attention",
  );
  problem = false;
  c.onCheckAgain();
  await settle();
  assert.equal(c.getViewModel().connections.state, "ok");
  await c.onContinue({ step: 4 });
  assert.equal(c.getViewModel().step, 5);
  c.dispose();
});

test("first_run_cancelling_the_folder_picker_keeps_the_folder", async () => {
  const c = flow(fakeApi());
  await c.onContinue({ step: 2, computerName: "Spare" });
  await c.onChooseFolder();
  assert.equal(c.getViewModel().buildsFolder, "~/SignalStory/builds");
  c.dispose();
});

test("first_run_unreachable_relay_on_step_3_does_not_move_on", async () => {
  const c = flow(
    fakeApi({
      heartbeat: async () => {
        throw new Error("offline");
      },
    }),
  );
  await c.onContinue({ step: 2, computerName: "Spare" });
  await c.onContinue({ step: 3 });
  const vm = c.getViewModel();
  assert.equal(vm.step, 3);
  assert.equal(vm.error, "We could not reach Signal Story. Try again.");
  c.dispose();
});

test("agent_order_is_the_computer_boards_order_the_relay_sorts_by", async () => {
  const fixture = JSON.parse(
    await readFile(
      new URL(
        "../../../../ui-refs/fixtures/admin/Computer.json",
        import.meta.url,
      ),
      "utf8",
    ),
  );
  // The relay pins the same file in `the_agent_order_is_the_computer_boards_order`.
  assert.deepEqual(
    AGENT_ORDER,
    fixture.agents.map((a) => a.agent),
  );
});
