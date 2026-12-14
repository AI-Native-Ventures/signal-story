// P6-T58: Rules and timers wired to the relay. The real typed client talks to a fake relay (fakeRulesRelay.mjs) that
// behaves like the real routes: all-or-nothing batch with versions, 409, 422 and one setting.changed row for each key.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import {
  BASE_SETTINGS,
  PHASE_4_SETTINGS,
  startFakeRelay,
} from "./fakeRulesRelay.mjs";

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

const STALE =
  "Someone else changed this setting. Review the new value and try again.";
const HOURS = "Hours before an entrepreneur gets the call";
const FROM = "Sending hours, from";
const TO = "Sending hours, to";

async function show(api) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { RulesTimersRoute } = await import("./RulesTimersRoute.tsx");
  const view = rtl.render(createElement(RulesTimersRoute, { api }));
  await rtl.waitFor(() =>
    rtl.screen.getByRole("heading", { name: "Rules and timers" }),
  );
  return { ...rtl, view };
}

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));
const press = (t, element) =>
  t.act(async () => {
    t.fireEvent.click(element);
    await flush();
  });
const field = (t, name) => t.screen.getByRole("textbox", { name });
const type = (t, name, value) =>
  t.fireEvent.change(field(t, name), { target: { value } });
const save = (t) => t.screen.getByRole("button", { name: "Save changes" });
const bar = (t) => t.screen.queryByText("You have changes that are not saved.");
const headings = (t) =>
  t.screen
    .getAllByRole("heading", { level: 2 })
    .map((h) => h.textContent)
    .filter((text) => text !== "Rules and timers");

test("the sections whose settings the relay lists are drawn, the others are absent", async () => {
  const before = startFakeRelay();
  const t = await show(before.api);
  assert.deepEqual(headings(t), [
    "When an owner goes quiet",
    "Sending",
    "Free previews from the website",
  ]);
  assert.equal(field(t, HOURS).value, "72");
  assert.equal(field(t, "New chats a day, per number").value, "30");
  t.cleanup();

  const after = startFakeRelay({
    settings: { ...BASE_SETTINGS, ...PHASE_4_SETTINGS },
  });
  const t2 = await show(after.api);
  assert.deepEqual(headings(t2), [
    "When an owner goes quiet",
    "When a payment fails",
    "Posts we put up for clients",
    "Sending",
    "Free previews from the website",
  ]);
});

test("change quiet hours and sending hours, Save once, reload: both persist, two setting.changed rows", async () => {
  const { relay, api } = startFakeRelay();
  const t = await show(api);
  type(t, HOURS, "48");
  type(t, FROM, "09:00");
  assert.ok(bar(t));
  await press(t, save(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.deepEqual(
    relay.activity.map((a) => [a.key, a.from, a.to]),
    [
      ["outreach.ignored_hours", 72, 48],
      ["outreach.send_start", "08:00", "09:00"],
    ],
  );
  // Reload: a new page over the same relay shows what was saved.
  t.cleanup();
  const again = await show(api);
  assert.equal(field(again, HOURS).value, "48");
  assert.equal(field(again, FROM).value, "09:00");
  assert.ok(!bar(again));
});

test("a stale value from another admin gives the 409 message and keeps the typed values", async () => {
  const { relay, api } = startFakeRelay();
  const t = await show(api);
  type(t, HOURS, "48");
  type(t, "Calls to try", "5");
  // Another admin saves the hours after this page loaded.
  relay.otherAdminSets("outreach.ignored_hours", 60);
  await press(t, save(t));
  await t.waitFor(() => t.screen.getByText(STALE));
  assert.equal(field(t, HOURS).value, "48", "the typed value stays");
  assert.equal(field(t, "Calls to try").value, "5", "so does the other edit");
  assert.equal(field(t, HOURS).getAttribute("aria-invalid"), "true");
  assert.ok(bar(t), "nothing was saved: the bar stays");
  assert.equal(
    relay.value("calls.max_tries"),
    3,
    "the whole section is all or nothing",
  );
  assert.equal(relay.value("outreach.ignored_hours"), 60);
  // Having read the new value, the person saves again and it goes through.
  await press(t, save(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.equal(relay.value("outreach.ignored_hours"), 48);
  assert.equal(relay.value("calls.max_tries"), 5);
});

test("a section that failed to save shows its error and the other sections stay saved", async () => {
  const { relay, api } = startFakeRelay();
  const t = await show(api);
  type(t, HOURS, "48");
  type(t, "New chats a day, per number", "25");
  // The relay allows one free preview for a contact at most 10 times.
  type(t, "Free previews for one number or email", "99");
  await press(t, save(t));
  await t.waitFor(() => t.screen.getByText("Use a value between 1 and 10."));
  assert.equal(relay.value("outreach.ignored_hours"), 48, "quiet was saved");
  assert.deepEqual(
    relay.numbers.map((n) => n.newChatsPerDay),
    [25, 25],
    "sending was saved",
  );
  assert.equal(
    relay.value("preview.per_contact"),
    1,
    "the failed section saved nothing",
  );
  assert.equal(field(t, "Free previews for one number or email").value, "99");
  assert.equal(
    field(t, "Free previews for one number or email").getAttribute(
      "aria-invalid",
    ),
    "true",
  );
  assert.ok(bar(t), "the failed section is still unsaved");
  // The saved sections are clean: Undo only has the failed one to put back.
  await press(t, t.screen.getByRole("button", { name: "Undo" }));
  assert.equal(field(t, HOURS).value, "48");
  assert.equal(field(t, "Free previews for one number or email").value, "1");
});

test("a field the relay has no setting for says so and is never shown as saved", async () => {
  const { relay, api } = startFakeRelay();
  const t = await show(api);
  const real = t.screen.getByRole("switch", {
    name: /Email addresses that must be real/,
  });
  await press(t, real);
  await press(t, save(t));
  await t.waitFor(() => t.screen.getByText("This cannot be saved yet."));
  assert.ok(bar(t));
  assert.equal(relay.batches, 0, "nothing was sent for it");
});

test("the confirm pill is written in the relay's words, and read back in the screen's", async () => {
  const { relay, api } = startFakeRelay();
  const t = await show(api);
  await press(t, t.screen.getByRole("button", { name: "WhatsApp only" }));
  await press(t, save(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.equal(relay.value("preview.confirm_method"), "whatsapp_only");
  t.cleanup();
  const again = await show(api);
  assert.equal(
    again.screen
      .getByRole("button", { name: "WhatsApp only" })
      .getAttribute("aria-pressed"),
    "true",
  );
});

test("an order the page itself refuses sends nothing, and one only the relay can see comes back under the field", async () => {
  const { relay, api } = startFakeRelay();
  const t = await show(api);
  type(t, FROM, "17:00");
  type(t, TO, "16:00");
  await press(t, save(t));
  assert.ok(bar(t));
  assert.equal(relay.requests.filter((r) => r.method === "PUT").length, 0);
  // Another admin narrowed the day after this page loaded: 10:00 is now after the end.
  type(t, TO, "18:00");
  type(t, FROM, "10:00");
  relay.window = { windowStart: "08:00", windowEnd: "09:00" };
  await press(t, save(t));
  await t.waitFor(() =>
    t.screen.getByText("Sending must start before it stops."),
  );
  assert.equal(field(t, FROM).value, "10:00");
  assert.ok(bar(t));
  assert.deepEqual(relay.window, { windowStart: "08:00", windowEnd: "09:00" });
});

test("new chats a day is written to every sending number, and with no number the page says so", async () => {
  const { relay, api } = startFakeRelay();
  const t = await show(api);
  type(t, "New chats a day, per number", "12");
  await press(t, save(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.deepEqual(
    relay.numbers.map((n) => n.newChatsPerDay),
    [12, 12],
  );
  t.cleanup();

  const none = startFakeRelay({ numbers: [] });
  const t2 = await show(none.api);
  type(t2, "New chats a day, per number", "12");
  await press(t2, save(t2));
  await t2.waitFor(() =>
    t2.screen.getByText("Connect a WhatsApp number first."),
  );
  assert.ok(bar(t2));
});

test("Phase 4's sections save through the same batch", async () => {
  const { relay, api } = startFakeRelay({
    settings: { ...BASE_SETTINGS, ...PHASE_4_SETTINGS },
  });
  const t = await show(api);
  type(t, "Days until someone calls", "9");
  await press(t, save(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.equal(relay.value("billing.call_day"), 9);
});

test("a role that may not change sending sees the page without that section", async () => {
  const { relay, api } = startFakeRelay();
  relay.sending = false;
  const t = await show(api);
  assert.deepEqual(headings(t), [
    "When an owner goes quiet",
    "Free previews from the website",
  ]);
});

test("a page that cannot load says so and loads again on a press", async () => {
  const { relay, api } = startFakeRelay();
  relay.failLoads = 1;
  const rtl = await import("@testing-library/react");
  const { createElement } = await import("react");
  const { RulesTimersRoute } = await import("./RulesTimersRoute.tsx");
  rtl.render(createElement(RulesTimersRoute, { api }));
  await rtl.waitFor(() =>
    rtl.screen.getByText("Rules and timers could not be loaded."),
  );
  await rtl.act(async () => {
    rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Try again" }));
    await flush();
  });
  await rtl.waitFor(() =>
    rtl.screen.getByRole("heading", { name: "Rules and timers" }),
  );
});

const CAPS_DIFFER =
  "Numbers have different limits. Saving sets them all to this value.";
const CAP_REFUSED = "This number cannot be changed right now.";

/** The wired hook on its own, for a save the frame would only show as a generic bar. */
async function hook(api) {
  const rtl = await import("@testing-library/react");
  const { useRulesSettings } = await import("./useRulesSettings.ts");
  const view = rtl.renderHook(() => useRulesSettings(api));
  await rtl.waitFor(() => assert.equal(view.result.current.status, "ready"));
  return { view, act: rtl.act };
}

async function saveRejection({ view, act }, patch) {
  let caught;
  await act(async () => {
    try {
      await view.result.current.onSave(patch);
    } catch (error) {
      caught = error;
    }
  });
  return caught;
}

test("a 500 in one section and a 422 in another: both reach the caller, neither is dropped", async () => {
  const { relay, api } = startFakeRelay();
  relay.batchStatusByKey = { "outreach.ignored_hours": 500 };
  const view = await hook(api);
  const caught = await saveRejection(view, {
    quiet: { quietHours: 48 },
    freePreviews: { perContact: 99 },
  });
  const { SettingsSaveError } = await import("../../screens/settingsSave.ts");
  const { SsApiError } = await import("../../api/client.ts");
  assert.ok(caught instanceof SettingsSaveError, String(caught));
  assert.equal(caught.fieldErrors.perContact, "Use a value between 1 and 10.");
  assert.ok(
    caught.cause instanceof SsApiError,
    "the 500 is attached, not dropped",
  );
  assert.equal(caught.cause.status, 500);
  assert.equal(relay.value("outreach.ignored_hours"), 72);
  assert.equal(relay.value("preview.per_contact"), 1);
});

test("a section the relay refuses with 500 does not hide another section's field error", async () => {
  const { relay, api } = startFakeRelay();
  relay.batchStatusByKey = { "outreach.ignored_hours": 500 };
  const t = await show(api);
  type(t, HOURS, "48");
  type(t, "Free previews for one number or email", "99");
  await press(t, save(t));
  await t.waitFor(() => t.screen.getByText("Use a value between 1 and 10."));
  assert.ok(bar(t));
  assert.equal(relay.value("outreach.ignored_hours"), 72);
  assert.equal(relay.value("preview.per_contact"), 1);
});

test("a 422 entry the page cannot map to a field is kept with the mapped ones, not dropped", async () => {
  const { relay, api } = startFakeRelay();
  relay.extraBatchErrors = [
    { key: "preview.not_a_field", message: "Extra refusal." },
  ];
  const view = await hook(api);
  const caught = await saveRejection(view, {
    freePreviews: { perContact: 99 },
  });
  const { SettingsSaveError } = await import("../../screens/settingsSave.ts");
  const { SsApiError } = await import("../../api/client.ts");
  assert.ok(caught instanceof SettingsSaveError, String(caught));
  assert.equal(caught.fieldErrors.perContact, "Use a value between 1 and 10.");
  assert.ok(
    caught.cause instanceof SsApiError,
    "the unmappable 422 is attached",
  );
  assert.equal(caught.cause.status, 422);
});

test("numbers with different caps are shown as different, not as the highest cap saved", async () => {
  const { relay, api } = startFakeRelay({
    numbers: [
      { id: "n1", newChatsPerDay: 30 },
      { id: "n2", newChatsPerDay: 20 },
    ],
  });
  const t = await show(api);
  assert.equal(field(t, "New chats a day, per number").value, "20");
  assert.ok(t.screen.getByText(CAPS_DIFFER));
  assert.ok(!bar(t), "nothing was typed, so nothing is unsaved");
  assert.deepEqual(
    relay.numbers.map((n) => n.newChatsPerDay),
    [30, 20],
  );
});

test("a number cap refused part-way through Sending stays unsaved, then a second Save finishes it", async () => {
  const { relay, api } = startFakeRelay({
    numbers: [
      { id: "n1", newChatsPerDay: 30 },
      { id: "n2", newChatsPerDay: 20 },
    ],
  });
  relay.capRefusals = { n2: 1 };
  const t = await show(api);
  type(t, "New chats a day, per number", "25");
  await press(t, save(t));
  await t.waitFor(() => t.screen.getByText(CAP_REFUSED));
  assert.deepEqual(
    relay.numbers.map((n) => n.newChatsPerDay),
    [25, 20],
    "the first number took the new cap, the second kept its own",
  );
  assert.equal(field(t, "New chats a day, per number").value, "25");
  assert.ok(
    bar(t),
    "Sending is not shown as saved while a number still differs",
  );
  await press(t, save(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.deepEqual(
    relay.numbers.map((n) => n.newChatsPerDay),
    [25, 25],
  );
  assert.ok(!t.screen.queryByText(CAPS_DIFFER));
});

test("sending hours saved while a cap is refused stay saved, and the section stays unsaved", async () => {
  const { relay, api } = startFakeRelay({
    numbers: [
      { id: "n1", newChatsPerDay: 30 },
      { id: "n2", newChatsPerDay: 20 },
    ],
  });
  relay.capRefusals = { n2: 1 };
  const t = await show(api);
  type(t, FROM, "09:00");
  type(t, "New chats a day, per number", "25");
  await press(t, save(t));
  await t.waitFor(() => t.screen.getByText(CAP_REFUSED));
  assert.equal(relay.window.windowStart, "09:00", "the hours went through");
  assert.deepEqual(
    relay.numbers.map((n) => n.newChatsPerDay),
    [25, 20],
  );
  assert.ok(bar(t), "the cap half is still unsaved");
  assert.equal(field(t, FROM).value, "09:00");
  // A second Save still has the refused cap to write: the section was not clean.
  await press(t, save(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.deepEqual(
    relay.numbers.map((n) => n.newChatsPerDay),
    [25, 25],
  );
  assert.equal(relay.window.windowStart, "09:00");
});

test("a field with no setting does not stop the rest of its section, and stays unsaved", async () => {
  const { relay, api } = startFakeRelay();
  const t = await show(api);
  const real = t.screen.getByRole("switch", {
    name: /Email addresses that must be real/,
  });
  await press(t, real);
  type(t, "Free previews for one number or email", "2");
  await press(t, save(t));
  await t.waitFor(() => t.screen.getByText("This cannot be saved yet."));
  assert.equal(
    relay.value("preview.per_contact"),
    2,
    "the sendable field saved",
  );
  assert.ok(bar(t), "the switch half is still unsaved");
  assert.equal(
    real.getAttribute("aria-checked"),
    "false",
    "the typed switch stays",
  );
});

test("a stale posts switch shows the relay's message in its own section", async () => {
  const { relay, api } = startFakeRelay({
    settings: { ...BASE_SETTINGS, ...PHASE_4_SETTINGS },
  });
  const t = await show(api);
  const post = t.screen.getByRole("switch", {
    name: "Post on the day unless the client says stop",
  });
  await press(t, post);
  relay.otherAdminSets("posts.post_on_day_default", true);
  await press(t, save(t));
  await t.waitFor(() => t.screen.getByText(STALE));
  assert.equal(
    post.getAttribute("aria-checked"),
    "false",
    "the typed value stays",
  );
  assert.ok(bar(t));
});

test("a stale confirm pill shows the relay's message in its own section", async () => {
  const { relay, api } = startFakeRelay();
  const t = await show(api);
  await press(t, t.screen.getByRole("button", { name: "WhatsApp only" }));
  relay.otherAdminSets("preview.confirm_method", "both");
  await press(t, save(t));
  await t.waitFor(() => t.screen.getByText(STALE));
  assert.ok(bar(t));
  // Editing the pill again answers the message.
  await press(t, t.screen.getByRole("button", { name: "WhatsApp only" }));
  assert.ok(!t.screen.queryByText(STALE));
});

test("a numeric retry-days value is shown as itself, not replaced by a constant", async () => {
  const { api } = startFakeRelay({
    settings: {
      ...BASE_SETTINGS,
      ...PHASE_4_SETTINGS,
      "billing.retry_days": { value: 5 },
    },
  });
  const t = await show(api);
  assert.equal(field(t, "Days until the card is tried again").value, "5");
});
