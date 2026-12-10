// PreviewReview screen: the note gate on "Send back to Designer", what both buttons send, the flagged check's note, the page
// tabs and Designer's picture, and that no page is ever run inside the app (no iframe). Each of these fails if its wiring is
// removed (renderToStaticMarkup never clicks).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(here, "../../../../ui-refs/fixtures/admin/PreviewReview.json"),
    "utf8",
  ),
);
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

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { PreviewReviewScreen } = await import("./PreviewReview.tsx");
  const view = (extra) =>
    createElement(PreviewReviewScreen, { vm: fixture, ...props, ...extra });
  const { container, rerender } = rtl.render(view());
  return {
    ...rtl,
    container,
    again: (extra) => rerender(view(extra)),
  };
}

const sendBack = (screen) =>
  screen.getByRole("button", { name: "Send back to Designer" });
const sendOwner = (screen) =>
  screen.getByRole("button", { name: "Send to the owner" });
const noteBox = (screen) => screen.getByLabelText("Tell Designer what to fix");
const isDisabled = (el) => el.getAttribute("aria-disabled") === "true";

test("Send back to Designer is disabled until the note has 3 characters", async () => {
  const sent = [];
  const t = await show({ onSendBack: (note) => sent.push(note) });
  t.fireEvent.change(noteBox(t.screen), { target: { value: "ab" } });
  assert.equal(isDisabled(sendBack(t.screen)), true);
  t.fireEvent.click(sendBack(t.screen));
  assert.deepEqual(sent, [], "a disabled button sends nothing");
  // Spaces do not count towards the 3.
  t.fireEvent.change(noteBox(t.screen), { target: { value: "  a  " } });
  assert.equal(isDisabled(sendBack(t.screen)), true);
  t.fireEvent.change(noteBox(t.screen), { target: { value: "abc" } });
  assert.equal(isDisabled(sendBack(t.screen)), false);
  t.fireEvent.click(sendBack(t.screen));
  assert.deepEqual(sent, ["abc"]);
});

test("the fixture's own note is long enough, so both buttons start enabled", async () => {
  const t = await show();
  assert.equal(isDisabled(sendBack(t.screen)), false);
  assert.equal(isDisabled(sendOwner(t.screen)), false);
});

test("both buttons call their handler with the note as typed (trimmed)", async () => {
  const calls = [];
  const t = await show({
    onSend: (note) => calls.push(["send", note]),
    onSendBack: (note) => calls.push(["back", note]),
  });
  t.fireEvent.change(noteBox(t.screen), {
    target: { value: "  Use her own photos.  " },
  });
  t.fireEvent.click(sendBack(t.screen));
  assert.deepEqual(calls, [["back", "Use her own photos."]]);
  t.cleanup();
  // The same note, from a fresh screen, through the other button.
  const u = await show({
    onSend: (note) => calls.push(["send", note]),
  });
  u.fireEvent.change(noteBox(u.screen), {
    target: { value: "  Use her own photos.  " },
  });
  u.fireEvent.click(sendOwner(u.screen));
  assert.deepEqual(calls, [
    ["back", "Use her own photos."],
    ["send", "Use her own photos."],
  ]);
});

test("Send to the owner does not wait for a note", async () => {
  const sent = [];
  const t = await show({ onSend: (note) => sent.push(note) });
  t.fireEvent.change(noteBox(t.screen), { target: { value: "" } });
  t.fireEvent.click(sendOwner(t.screen));
  assert.deepEqual(sent, [""]);
});

test("one press is one send: a second press while the first is on its way does nothing", async () => {
  let calls = 0;
  let finish = () => {};
  const t = await show({
    onSend: () => {
      calls += 1;
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  t.fireEvent.click(sendOwner(t.screen));
  t.fireEvent.click(sendOwner(t.screen));
  assert.equal(calls, 1);
  assert.equal(
    isDisabled(sendBack(t.screen)),
    true,
    "the other button waits too",
  );
  await t.act(async () => finish());
  // The send went through, so neither button sends again, even though the view model has not said "Sent" yet.
  t.fireEvent.click(sendOwner(t.screen));
  t.fireEvent.click(sendOwner(t.screen));
  assert.equal(calls, 1, "a second press after success does not send");
  assert.equal(isDisabled(sendOwner(t.screen)), true);
  assert.equal(isDisabled(sendBack(t.screen)), true);
});

test("after Send back to Designer goes through, neither button sends again", async () => {
  const calls = [];
  const t = await show({
    onSend: () => calls.push("send"),
    onSendBack: () => calls.push("back"),
  });
  t.fireEvent.click(sendBack(t.screen));
  await t.act(async () => {});
  t.fireEvent.click(sendBack(t.screen));
  t.fireEvent.click(sendOwner(t.screen));
  assert.deepEqual(calls, ["back"]);
});

test("a new view model (another preview, or a new state) lets the buttons send again", async () => {
  const calls = [];
  const t = await show({ onSend: (note) => calls.push(note) });
  t.fireEvent.click(sendOwner(t.screen));
  await t.act(async () => {});
  assert.equal(isDisabled(sendOwner(t.screen)), true);
  // The same preview, rebuilt (a new object, same business and state): still locked.
  t.again({ vm: { ...fixture } });
  assert.equal(isDisabled(sendOwner(t.screen)), true);
  // Another state: the parent has moved on.
  t.again({ vm: { ...fixture, state: "Ready" } });
  assert.equal(isDisabled(sendOwner(t.screen)), false);
  t.fireEvent.click(sendOwner(t.screen));
  assert.equal(calls.length, 2);
  await t.act(async () => {});
  assert.equal(isDisabled(sendOwner(t.screen)), true);
  // Another preview.
  t.again({ vm: { ...fixture, state: "Ready", business: "Kasi Coals" } });
  assert.equal(isDisabled(sendOwner(t.screen)), false);
});

test("a send that finishes after the view model moved on locks nothing", async () => {
  let finish = () => {};
  const t = await show({
    onSend: () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  });
  t.fireEvent.click(sendOwner(t.screen));
  t.again({ vm: { ...fixture, state: "Ready" } });
  await t.act(async () => finish());
  assert.equal(isDisabled(sendOwner(t.screen)), false);
});

test("pressing the picture calls onOpenPreview with the preview address, by click, Enter and Space", async () => {
  const opened = [];
  const t = await show({ onOpenPreview: (url) => opened.push(url) });
  const picture = () =>
    t.screen.getByRole("button", { name: "Open the preview" });
  t.fireEvent.click(picture());
  t.fireEvent.keyDown(picture(), { key: "Enter" });
  t.fireEvent.keyDown(picture(), { key: " " });
  t.fireEvent.keyDown(picture(), { key: "a" });
  t.fireEvent.keyDown(picture(), { key: "Enter", repeat: true });
  const url = fixture.previewUrl;
  assert.deepEqual(opened, [url, url, url]);
  assert.equal(picture().getAttribute("tabindex"), "0");
});

test("the picture adds no visible words: its name is for screen readers only", async () => {
  const t = await show();
  const picture = t.screen.getByRole("button", { name: "Open the preview" });
  assert.equal(picture.textContent, "Home page, as the owner will see it");
});

test("with no preview address the picture is inert: no button, no call", async () => {
  const opened = [];
  const t = await show({
    vm: { ...fixture, previewUrl: null },
    onOpenPreview: (url) => opened.push(url),
  });
  assert.equal(
    t.screen.queryByRole("button", { name: "Open the preview" }),
    null,
  );
  t.fireEvent.click(t.screen.getByText("Home page, as the owner will see it"));
  assert.deepEqual(opened, []);
});

test("with no handler wired, pressing the picture does nothing", async () => {
  const t = await show();
  t.fireEvent.click(t.screen.getByRole("button", { name: "Open the preview" }));
  assert.ok(t.screen.getByRole("button", { name: "Open the preview" }));
});

test("the picture opens only from its own keys, not from a key pressed inside it", async () => {
  const opened = [];
  const t = await show({
    vm: { ...fixture, shotUrl: "https://shots.example.test/home.png" },
    onOpenPreview: (url) => opened.push(url),
  });
  t.fireEvent.keyDown(
    t.screen.getByRole("img", { name: /page, as the owner/ }),
    {
      key: "Enter",
    },
  );
  assert.deepEqual(opened, []);
});

test("a refused send says so, and the button can be pressed again", async () => {
  const errors = console.error;
  console.error = () => {};
  try {
    const t = await show({ onSend: () => Promise.reject(new Error("no")) });
    t.fireEvent.click(sendOwner(t.screen));
    const alert = await t.screen.findByRole("alert");
    assert.equal(alert.textContent, "That did not go. Try again.");
    assert.equal(isDisabled(sendOwner(t.screen)), false);
  } finally {
    console.error = errors;
  }
});

test("a sent preview cannot be sent again", async () => {
  const calls = [];
  const t = await show({
    vm: { ...fixture, state: "Sent" },
    onSend: () => calls.push("send"),
    onSendBack: () => calls.push("back"),
  });
  assert.equal(isDisabled(sendOwner(t.screen)), true);
  assert.equal(isDisabled(sendBack(t.screen)), true);
  t.fireEvent.click(sendOwner(t.screen));
  t.fireEvent.click(sendBack(t.screen));
  assert.deepEqual(calls, []);
});

test("the state badge says where the preview stands", async () => {
  for (const state of ["Held back", "Ready", "Sent"]) {
    const t = await show({ vm: { ...fixture, state } });
    assert.ok(t.screen.getAllByText(state).length > 0);
    t.cleanup();
  }
});

test("a flagged check shows its note, and a check that passed shows none", async () => {
  const t = await show();
  const flagged = t.screen.getByText("Photos show this business").closest("li");
  assert.ok(t.within(flagged).getByText("2 photos show a barber shop"));
  assert.equal(t.within(flagged).getByRole("img").textContent, "!");
  const passed = t.screen.getByText("Spelling").closest("li");
  assert.equal(passed.querySelectorAll("span span span").length, 0);
  assert.equal(
    t.within(passed).getByRole("img").getAttribute("aria-label"),
    "Done",
  );
});

test("the page tabs call onPage and switch at once; Designer's picture follows the view model", async () => {
  const pages = [];
  const t = await show({
    vm: { ...fixture, shotUrl: "https://shots.example.test/home.png" },
    onPage: (page) => pages.push(page),
  });
  const tab = (name) => t.screen.getByRole("button", { name });
  assert.equal(tab("Home").getAttribute("aria-pressed"), "true");
  assert.equal(tab("Prices").getAttribute("aria-pressed"), "false");
  t.fireEvent.click(tab("Prices"));
  assert.deepEqual(pages, ["Prices"]);
  assert.equal(tab("Prices").getAttribute("aria-pressed"), "true");
  assert.equal(tab("Home").getAttribute("aria-pressed"), "false");
  const shot = () =>
    t.screen.getByRole("img", { name: /page, as the owner will see it/ });
  assert.equal(
    shot().getAttribute("src"),
    "https://shots.example.test/home.png",
  );
  t.again({
    vm: {
      ...fixture,
      activePage: "Prices",
      shotUrl: "https://shots.example.test/prices.png",
    },
  });
  assert.equal(
    shot().getAttribute("src"),
    "https://shots.example.test/prices.png",
  );
  assert.equal(
    shot().getAttribute("alt"),
    "Prices page, as the owner will see it",
  );
});

test("pressing the tab that is on keeps it on", async () => {
  const t = await show();
  t.fireEvent.click(t.screen.getByRole("button", { name: "Home" }));
  assert.equal(
    t.screen.getByRole("button", { name: "Home" }).getAttribute("aria-pressed"),
    "true",
  );
});

test("the screen never holds an iframe: an AI-built page does not run inside the app", async () => {
  const t = await show({
    vm: { ...fixture, shotUrl: "https://shots.example.test/home.png" },
  });
  assert.equal(t.container.querySelector("iframe"), null);
  assert.equal(t.container.querySelector("embed, object, webview"), null);
  t.again({ vm: fixture });
  assert.equal(t.container.querySelector("iframe"), null);
});

test("a new draft from the server replaces the note, the same draft rebuilt does not", async () => {
  const t = await show();
  t.fireEvent.change(noteBox(t.screen), { target: { value: "My own words" } });
  t.again({ vm: { ...fixture } });
  assert.equal(noteBox(t.screen).value, "My own words");
  t.again({ vm: { ...fixture, note: "A fresh draft" } });
  assert.equal(noteBox(t.screen).value, "A fresh draft");
});
