// client/Language behaviour: two languages, one picked at a time, a press reports the pick, and a new view model wins over
// an older pick. The pixels and copy: test:screens (client/Language).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { LanguageVm } from "./Language.vm.ts";

const vm = fixture<LanguageVm>("Language");
setupDom();

async function open(props: Record<string, unknown> = {}, v: LanguageVm = vm) {
  const { LanguageScreen } = await import("./Language.tsx");
  const view = await draw(LanguageScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: LanguageVm) => view.show({ vm: next, ...props } as never),
  };
}

const pressed = () =>
  [...document.querySelectorAll("button[aria-pressed]")].map((b) =>
    b.getAttribute("aria-pressed"),
  );

test("language_choices: English picked, Français not, and the note", async () => {
  const { body } = await open();
  assert.equal(body.getByRole("heading", { level: 1 }).textContent, "Language");
  assert.ok(body.getByText("This app and our messages to you."));
  assert.ok(body.getByRole("button", { name: "English" }));
  assert.ok(body.getByRole("button", { name: "Français" }));
  assert.deepEqual(pressed(), ["true", "false"]);
  assert.ok(
    body.getByText(
      "Your website and posts stay in the language of your customers. Ask for a change if you want both.",
    ),
  );
});

test("a press picks that language, un-picks the other and reports it", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onPick: (language: string) => seen.push(language),
  });
  fireEvent.click(body.getByRole("button", { name: "Français" }));
  assert.deepEqual(pressed(), ["false", "true"]);
  fireEvent.click(body.getByRole("button", { name: "English" }));
  assert.deepEqual(pressed(), ["true", "false"]);
  assert.deepEqual(seen, ["fr", "en"]);
});

test("a new view model wins over an older pick", async () => {
  const { body, fireEvent, show } = await open();
  fireEvent.click(body.getByRole("button", { name: "Français" }));
  assert.deepEqual(pressed(), ["false", "true"]);
  show({ ...vm, language: "fr" });
  assert.deepEqual(pressed(), ["false", "true"]);
  show({ ...vm, language: "en" });
  assert.deepEqual(pressed(), ["true", "false"]);
  fireEvent.click(body.getByRole("button", { name: "Français" }));
  show({ ...vm, language: "fr" });
  assert.deepEqual(pressed(), ["false", "true"]);
});
