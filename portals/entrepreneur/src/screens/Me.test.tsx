// entrepreneur/Me: each row names its page and captions it with what is set now, and each row goes there.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom, recorder } from "../../tests/unit/dom.ts";
import { MeScreen, hoursCaption } from "./Me.tsx";
import type { MeVm } from "./Me.vm.ts";

installDom();
const vm = fixture<MeVm>("Me");

test("the header and each row's caption follow the view model", async () => {
  const { body } = await draw(MeScreen, { vm });
  assert.ok(body.getByRole("heading", { level: 1, name: "Thabo M." }));
  assert.ok(body.getByText("Tembisa. With Signal Story since October."));
  assert.ok(body.getByText("Signed 12 October"));
  assert.ok(body.getByText("Capitec, account ending 4410"));
  assert.ok(body.getByText("082 555 0190"));
  assert.ok(body.getByText("Mornings, 10 to 20 hours a week"));
  assert.ok(body.getByText("English"));
  assert.equal(hoursCaption(vm), "Mornings, 10 to 20 hours a week");
  assert.equal(
    hoursCaption({ ...vm, timesOfDay: [] }),
    "10 to 20 hours a week",
  );
});

test("each row goes to its page", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(MeScreen, { vm, onNavigate });
  for (const name of [
    /My agreement/,
    /Where we pay you/,
    /My photo/,
    /My number/,
    /My hours/,
    /Language/,
    /Take a break/,
    /Leave Signal Story/,
  ]) {
    fireEvent.click(body.getByRole("link", { name }));
  }
  assert.deepEqual(paths, [
    "/agreement",
    "/earnings/bank",
    "/me/photo",
    "/me/number",
    "/me/hours",
    "/me/language",
    "/me/break",
    "/me/leave",
  ]);
});

test("an unsigned agreement and no bank hide those captions, and the back arrow goes to calls", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(MeScreen, {
    vm: {
      ...vm,
      agreementSignedOn: null,
      bank: null,
      languageName: "Français",
    },
    onNavigate,
  });
  assert.equal(body.queryByText(/Signed/), null);
  assert.equal(body.queryByRole("link", { name: /Where we pay you/ }), null);
  assert.ok(body.getByText("Français"));
  const back = Array.from(document.querySelectorAll("a")).find(
    (a) => a.getAttribute("href") === "/calls" && !a.textContent,
  );
  assert.ok(back);
  fireEvent.click(back as HTMLElement);
  assert.deepEqual(paths, ["/calls"]);
});
