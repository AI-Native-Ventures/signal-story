// P1-T14: the first run and the Computer screen in a DOM (jsdom + @testing-library/react). The boards themselves are
// checked pixel for pixel by `pnpm -C desktop test:screens --grep "FirstRun|Computer"`; these tests click and type.
// Every test fails when the wiring it names is removed. The API and the native host are plain fakes, so nothing here
// touches a network, a disk, the folder picker or the operating system's key store.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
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

const fixtures = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../../ui-refs/fixtures/admin",
);
const load = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { ComputerScreen } = await import("../screens/Computer.tsx");
  const { FirstRunFlow } = await import("./FirstRunFlow.tsx");
  const { ComputerSettings } = await import("./ComputerSettings.tsx");
  return {
    createElement,
    ...rtl,
    ComputerScreen,
    FirstRunFlow,
    ComputerSettings,
  };
}

const isDisabled = (el) => el.getAttribute("aria-disabled") === "true";

const host = (over = {}) => ({
  platform: "macos",
  appVersion: "1.4.2",
  homeDir: "/Users/ada",
  deviceName: "Ada's MacBook Pro",
  chooseFolder: async () => null,
  folderSize: async () => 3_100_000_000,
  ...over,
});

const apiFor = (over = {}) => ({
  link: async () => ({ id: "c1" }),
  heartbeat: async () => ({ heartbeatSeconds: 30 }),
  list: async () => ({ computers: [], agentsHaveHome: false }),
  rename: async () => {},
  getSetting: async () => 10,
  setHome: async () => {},
  saveSetting: async () => {},
  ...over,
});

// ---------- first run ----------

test("first_run_journey_ends_on_home_and_step_3_opens_the_folder_picker", async () => {
  const t = await tools();
  const done = [];
  const picked = [];
  const calls = [];
  const api = apiFor({
    link: async (input) => {
      calls.push(["link", input.name]);
      return { id: "c1" };
    },
    setHome: async (id) => void calls.push(["setHome", id]),
  });
  t.render(
    t.createElement(t.FirstRunFlow, {
      api,
      host: host({
        chooseFolder: async (start) => {
          picked.push(start);
          return "/Users/ada/Sites/builds";
        },
      }),
      signedInAs: "Ada M.",
      onDone: (d) => done.push(d),
    }),
  );
  // Step 2: the name field starts with the computer's own name; Continue links it.
  const name = t.screen.getByLabelText("Computer name");
  assert.equal(name.value, "Ada's MacBook Pro");
  t.fireEvent.change(name, { target: { value: "Office Mac mini" } });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Continue" }));
  await t.screen.findByText("Builds folder");
  assert.deepEqual(calls[0], ["link", "Office Mac mini"]);
  // Step 3: Choose folder opens the native picker; the answer shows.
  t.fireEvent.click(t.screen.getByRole("button", { name: "Choose folder" }));
  await t.screen.findAllByText("~/Sites/builds");
  assert.deepEqual(picked, ["/Users/ada/SignalStory/builds"]);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Continue" }));
  // Step 4 passes (no connection check exists yet), step 5 starts the agents.
  await t.waitFor(() =>
    assert.equal(
      isDisabled(t.screen.getByRole("button", { name: "Continue" })),
      false,
    ),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Continue" }));
  await t.waitFor(() =>
    assert.equal(t.screen.getAllByRole("listitem").length, 5),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Continue" }));
  await t.waitFor(() => assert.equal(done.length, 1));
  assert.deepEqual(calls.at(-1), ["setHome", "c1"]);
  assert.equal(done[0].home, true);
  done[0].heartbeat.stop();
});

test("first_run_continue_is_blocked_for_an_empty_name", async () => {
  const t = await tools();
  const calls = [];
  t.render(
    t.createElement(t.FirstRunFlow, {
      api: apiFor({
        link: async () => {
          calls.push(1);
          return { id: "c1" };
        },
      }),
      host: host(),
      signedInAs: "Ada M.",
      onDone: () => {},
    }),
  );
  t.fireEvent.change(t.screen.getByLabelText("Computer name"), {
    target: { value: "  " },
  });
  const button = t.screen.getByRole("button", { name: "Continue" });
  assert.equal(isDisabled(button), true);
  t.fireEvent.click(button);
  await new Promise((r) => setImmediate(r));
  assert.equal(calls.length, 0);
});

test("first_run_unhealthy_connection_blocks_continue_and_check_again_runs_the_check", async () => {
  const t = await tools();
  let checks = 0;
  const api = apiFor({
    checkConnections: async () => {
      checks += 1;
      return checks === 1
        ? {
            problem: {
              name: "WhatsApp Business",
              message: "We could not reach WhatsApp Business.",
            },
          }
        : {};
    },
  });
  t.render(
    t.createElement(t.FirstRunFlow, {
      api,
      host: host(),
      signedInAs: "Ada M.",
      onDone: () => {},
    }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Continue" }));
  await t.screen.findByText("Builds folder");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Continue" }));
  await t.screen.findByText("We could not reach WhatsApp Business.");
  assert.equal(
    isDisabled(t.screen.getByRole("button", { name: "Continue" })),
    true,
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Check again" }));
  await t.waitFor(() =>
    assert.equal(
      isDisabled(t.screen.getByRole("button", { name: "Continue" })),
      false,
    ),
  );
  assert.equal(checks, 2);
});

// ---------- the Computer screen ----------

const takeoverBox = (t) =>
  t.screen.getByLabelText("Minutes before the agents move");

test("computer_takeover_edit_saves_only_the_takeover_setting", async () => {
  const t = await tools();
  const saved = [];
  t.render(
    t.createElement(t.ComputerScreen, {
      vm: { ...load("Computer"), unsaved: false },
      onSave: (patch) => void saved.push(patch),
    }),
  );
  assert.equal(
    t.screen.queryByText("You have changes that are not saved."),
    null,
  );
  t.fireEvent.change(takeoverBox(t), { target: { value: "15" } });
  t.screen.getByText("You have changes that are not saved.");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await t.waitFor(() => assert.deepEqual(saved, [{ takeoverMinutes: 15 }]));
});

test("computer_takeover_outside_1_to_120_blocks_save_and_undo_restores", async () => {
  const t = await tools();
  const saved = [];
  t.render(
    t.createElement(t.ComputerScreen, {
      vm: { ...load("Computer"), unsaved: false },
      onSave: (patch) => void saved.push(patch),
    }),
  );
  for (const bad of ["0", "121", "ten", ""]) {
    t.fireEvent.change(takeoverBox(t), { target: { value: bad } });
    assert.equal(
      isDisabled(t.screen.getByRole("button", { name: "Save changes" })),
      true,
      `"${bad}" blocks Save`,
    );
    t.screen.getByText("Use a whole number from 1 to 120.");
  }
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  assert.deepEqual(saved, []);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Undo" }));
  assert.equal(takeoverBox(t).value, "10");
});

test("computer_switches_and_off_hours_report_their_edits", async () => {
  const t = await tools();
  const changes = [];
  t.render(
    t.createElement(t.ComputerScreen, {
      vm: load("Computer"),
      onChange: (patch) => changes.push(patch),
    }),
  );
  t.fireEvent.click(
    t.screen.getByRole("switch", { name: "Only work when plugged in" }),
  );
  t.fireEvent.click(
    t.screen.getByRole("switch", { name: "Keep this computer awake" }),
  );
  t.fireEvent.change(
    t.screen.getByLabelText("Hours off before a WhatsApp message"),
    {
      target: { value: "6" },
    },
  );
  assert.deepEqual(changes, [
    { pluggedInOnly: true },
    { keepAwake: false },
    { offHours: 6 },
  ]);
});

test("computer_link_another_and_update_call_the_parent", async () => {
  const t = await tools();
  const log = [];
  t.render(
    t.createElement(t.ComputerScreen, {
      vm: load("Computer"),
      onLinkAnother: () => log.push("link"),
      onUpdate: () => log.push("update"),
    }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Link another" }));
  t.fireEvent.click(t.screen.getByText("Update to 1.4.3"));
  assert.deepEqual(log, ["link", "update"]);
});

test("computer_shows_every_agent_with_where_it_runs", async () => {
  const t = await tools();
  t.render(t.createElement(t.ComputerScreen, { vm: load("Computer") }));
  const table = t.screen.getByRole("table", { name: "Agents" });
  const rows = t.within(table).getAllByRole("row");
  assert.equal(rows.length, 8, "a header and seven agents");
  for (const name of [
    "Scout",
    "Designer",
    "Publisher",
    "Messenger",
    "Support",
    "Success",
    "Bookkeeper",
  ]) {
    t.within(table).getByText(name);
  }
});

// ---------- the container ----------

const record = (over = {}) => ({
  id: "c2",
  name: "Ada's MacBook Pro",
  platform: "macos",
  appVersion: "1.4.2",
  buildsFolder: "~/SignalStory/builds",
  buildsFolderBytes: 3_100_000_000,
  lastHeartbeatAt: "2026-12-10T08:00:00Z",
  linkedAt: "2026-12-01T08:00:00Z",
  online: true,
  role: "standing_by",
  agents: [],
  ai: null,
  thisComputer: true,
  jobsWaiting: 0,
  ...over,
});

test("computer_settings_saves_takeover_through_the_api_and_reloads", async () => {
  const t = await tools();
  const saved = [];
  let minutes = 10;
  const api = apiFor({
    list: async () => ({ computers: [record()], agentsHaveHome: false }),
    getSetting: async () => minutes,
    saveSetting: async (key, value) => {
      saved.push([key, value]);
      minutes = value;
    },
  });
  t.render(t.createElement(t.ComputerSettings, { api }));
  const box = await t.screen.findByLabelText("Minutes before the agents move");
  assert.equal(box.value, "10");
  t.fireEvent.change(box, { target: { value: "20" } });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await t.waitFor(() =>
    assert.deepEqual(saved, [["computers.takeover_minutes", 20]]),
  );
  await t.waitFor(() =>
    assert.equal(
      t.screen.queryByText("You have changes that are not saved."),
      null,
    ),
  );
  assert.equal(
    t.screen.getByLabelText("Minutes before the agents move").value,
    "20",
  );
});

test("computer_settings_sends_a_device_that_is_not_a_computer_to_the_first_run", async () => {
  const t = await tools();
  let sent = 0;
  const api = apiFor({
    list: async () => ({
      computers: [record({ thisComputer: false })],
      agentsHaveHome: false,
    }),
  });
  t.render(
    t.createElement(t.ComputerSettings, { api, onNotSetUp: () => (sent += 1) }),
  );
  await t.waitFor(() => assert.equal(sent, 1));
});

test("computer_settings_a_failed_load_says_so_and_can_be_retried", async () => {
  const t = await tools();
  let fail = true;
  const api = apiFor({
    list: async () => {
      if (fail) throw new Error("down");
      return { computers: [record()], agentsHaveHome: false };
    },
  });
  t.render(t.createElement(t.ComputerSettings, { api }));
  await t.screen.findByText(/We could not load the computers/);
  fail = false;
  t.fireEvent.click(t.screen.getByRole("button", { name: "Check again" }));
  await t.screen.findByLabelText("Minutes before the agents move");
});
