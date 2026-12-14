// entrepreneur/Language: the view model's language starts picked, picking another moves the pick, and Save
// posts the one language on screen.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom } from "../../tests/unit/dom.ts";
import { LanguageScreen } from "./Language.tsx";
import type { LanguageVm } from "./Language.vm.ts";

installDom();
const vm = fixture<LanguageVm>("Language");

test("English starts picked and the note about owners is shown", async () => {
  const { body } = await draw(LanguageScreen, { vm });
  assert.equal(
    body.getByRole("button", { name: /English/ }).getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    body.getByRole("button", { name: /Français/ }).getAttribute("aria-pressed"),
    "false",
  );
  assert.ok(
    body.getByText(
      "Each business owner picks their own language. You see it on the call brief.",
    ),
  );
});

test("picking Français and saving posts that one language", async () => {
  const sent: { language: string }[] = [];
  const { body, fireEvent } = await draw(LanguageScreen, {
    vm,
    onSave: (b) => sent.push(b),
  });
  fireEvent.click(body.getByRole("button", { name: /Français/ }));
  assert.equal(
    body.getByRole("button", { name: /Français/ }).getAttribute("aria-pressed"),
    "true",
  );
  fireEvent.click(body.getByRole("button", { name: "Save" }));
  assert.deepEqual(sent, [{ language: "fr" }]);
});

test("a new view model is never ignored: its language shows until she picks", async () => {
  const { body, show } = await draw(LanguageScreen, { vm });
  show({ vm: { ...vm, language: "fr" } });
  assert.equal(
    body.getByRole("button", { name: /Français/ }).getAttribute("aria-pressed"),
    "true",
  );
});
