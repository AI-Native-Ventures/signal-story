// client/PostSettings behaviour: two choice cards, the chosen one is what Save reports, and the chosen card follows the
// saved mode when the view model changes. The pixels and the exact copy are checked by
// `pnpm -C portals/client test:screens` (visual entry client/PostSettings).
import assert from "node:assert/strict";
import { test } from "node:test";
import { fixtureOf, setupDom } from "../../tests/unit/dom-p4.ts";
import type { PostSettingsVm, PostingMode } from "./PostSettings.vm.ts";

setupDom();
const fixture = fixtureOf<PostSettingsVm>("PostSettings");

async function draw(vm: PostSettingsVm, saved?: PostingMode[]) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { PostSettingsScreen } = await import("./PostSettings.tsx");
  const props = (next: PostSettingsVm) => ({
    vm: next,
    onSave: (mode: PostingMode) => saved?.push(mode),
  });
  const view = render(createElement(PostSettingsScreen, props(vm)));
  const show = (next: PostSettingsVm) =>
    view.rerender(createElement(PostSettingsScreen, props(next)));
  return { ...view, show, fireEvent, body: within(document.body) };
}

const card = (
  body: { getByRole: (role: string, options: { name: RegExp }) => HTMLElement },
  name: RegExp,
) => body.getByRole("button", { name });

test("settings_cards: both cards with their words, the first chosen, the note and Save", async () => {
  const { body } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "How we post for you",
  );
  assert.ok(body.getByText("Choose what happens when a post is ready."));
  const onTheDay = card(body, /Post on the day/);
  const waitForOk = card(body, /Wait for my OK/);
  assert.ok(onTheDay.textContent?.includes("Unless I tap Fix this first"));
  assert.ok(
    waitForOk.textContent?.includes("Nothing goes out until I tap Looks good"),
  );
  assert.equal(onTheDay.getAttribute("aria-pressed"), "true");
  assert.equal(waitForOk.getAttribute("aria-pressed"), "false");
  assert.ok(
    body.getByText(
      "If you choose Wait for my OK and don't answer, the post waits. We remind you on WhatsApp.",
    ),
  );
  assert.ok(body.getByRole("button", { name: "Save" }));
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/posts/check",
  );
  assert.ok(body.getByRole("group", { name: "How we post for you" }));
});

test("Save reports the chosen mode: the saved one untouched, then the other, then back", async () => {
  const saved: PostingMode[] = [];
  const { body, fireEvent } = await draw(fixture, saved);
  fireEvent.click(body.getByRole("button", { name: "Save" }));
  assert.deepEqual(saved, ["on_the_day"]);
  fireEvent.click(card(body, /Wait for my OK/));
  assert.equal(
    card(body, /Wait for my OK/).getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    card(body, /Post on the day/).getAttribute("aria-pressed"),
    "false",
  );
  fireEvent.click(body.getByRole("button", { name: "Save" }));
  assert.deepEqual(saved, ["on_the_day", "wait_for_ok"]);
  fireEvent.click(card(body, /Post on the day/));
  fireEvent.click(body.getByRole("button", { name: "Save" }));
  assert.deepEqual(saved, ["on_the_day", "wait_for_ok", "on_the_day"]);
});

test("tapping the chosen card again does not leave nothing chosen", async () => {
  const saved: PostingMode[] = [];
  const { body, fireEvent } = await draw(fixture, saved);
  fireEvent.click(card(body, /Post on the day/));
  assert.equal(
    card(body, /Post on the day/).getAttribute("aria-pressed"),
    "true",
  );
  fireEvent.click(body.getByRole("button", { name: "Save" }));
  assert.deepEqual(saved, ["on_the_day"]);
});

test("the chosen card follows the saved mode when the view model changes, and keeps a choice that is not saved yet otherwise", async () => {
  const { body, show, fireEvent } = await draw(fixture);
  fireEvent.click(card(body, /Wait for my OK/));
  show({ ...fixture, saving: true });
  assert.equal(
    card(body, /Wait for my OK/).getAttribute("aria-pressed"),
    "true",
    "a save in flight does not undo the choice",
  );
  show({ ...fixture, mode: "wait_for_ok", saving: false });
  assert.equal(
    card(body, /Wait for my OK/).getAttribute("aria-pressed"),
    "true",
  );
  show({ ...fixture, mode: "on_the_day" });
  assert.equal(
    card(body, /Post on the day/).getAttribute("aria-pressed"),
    "true",
    "another phone saved the other mode",
  );
  assert.equal(
    card(body, /Wait for my OK/).getAttribute("aria-pressed"),
    "false",
  );
});

test("while saving, Save shows its busy look and a tap does nothing", async () => {
  const saved: PostingMode[] = [];
  const { body, fireEvent } = await draw({ ...fixture, saving: true }, saved);
  const save = body.getByRole("button", { name: "Save" });
  assert.equal(save.getAttribute("aria-busy"), "true");
  fireEvent.click(save);
  assert.deepEqual(saved, []);
});
