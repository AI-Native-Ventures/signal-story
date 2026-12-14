// entrepreneur/ApplyForm behaviour: Next waits for the three fields, the pills build the request body, and a failure shows its
// own sentence. The pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens` (entrepreneur/ApplyForm);
// this file checks what a picture cannot. The host component below does what the app's route will: it keeps the view model
// the screen hands back.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { useState } from "react";
import { installDom, testing } from "../../tests/unit/entry/dom-kit.ts";
import {
  type ApplyFormVm,
  applyRequest,
  canGoNext,
  emptyApplyForm,
  sendFailed,
  sendStarted,
} from "./ApplyForm.vm.ts";

const fixture: ApplyFormVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/ApplyForm.json",
    ),
    "utf8",
  ),
);

installDom();

/** The screen with a view model of its own, as the route will hold it. `seen` is the newest view model the screen handed back. */
async function draw(start: ApplyFormVm) {
  const { render, within, fireEvent } = await testing();
  const { ApplyFormScreen } = await import("./ApplyForm.tsx");
  const seen = { vm: start, next: 0 };
  function Host() {
    const [vm, setVm] = useState(start);
    seen.vm = vm;
    return (
      <ApplyFormScreen
        vm={vm}
        onChange={setVm}
        onNext={() => {
          seen.next += 1;
        }}
      />
    );
  }
  const view = render(<Host />);
  return { ...view, fireEvent, body: within(document.body), seen };
}

const next = (body: Awaited<ReturnType<typeof draw>>["body"]) =>
  body.getByRole("button", { name: "Next" });

test("the board's data fills the page: three fields, six languages, three hour choices", async () => {
  const { body } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "About you",
  );
  assert.equal(
    (body.getByLabelText("Name") as HTMLInputElement).value,
    "Nandi P.",
  );
  assert.equal(
    (body.getByLabelText("WhatsApp number") as HTMLInputElement).value,
    "073 555 0118",
  );
  assert.equal(
    (body.getByLabelText("Where you live") as HTMLInputElement).value,
    "Alexandra",
  );
  const pressed = (name: string) =>
    body.getByRole("button", { name }).getAttribute("aria-pressed");
  assert.deepEqual(
    ["English", "Zulu", "Sotho", "Tsonga", "Xhosa", "Other"].map(pressed),
    ["true", "true", "false", "false", "false", "false"],
  );
  assert.deepEqual(["Under 10", "10 to 20", "Over 20"].map(pressed), [
    "false",
    "true",
    "false",
  ]);
});

test("Next is disabled until the name, the WhatsApp number and where you live are all filled", async () => {
  const { body, fireEvent, seen } = await draw(emptyApplyForm("/join"));
  assert.equal(next(body).getAttribute("aria-disabled"), "true");
  fireEvent.click(next(body));
  assert.equal(seen.next, 0, "a tap on a disabled Next does nothing");

  fireEvent.change(body.getByLabelText("Name"), {
    target: { value: "Nandi P." },
  });
  fireEvent.change(body.getByLabelText("WhatsApp number"), {
    target: { value: "073 555 0118" },
  });
  assert.equal(
    next(body).getAttribute("aria-disabled"),
    "true",
    "two of three is not enough",
  );
  fireEvent.change(body.getByLabelText("Where you live"), {
    target: { value: "   " },
  });
  assert.equal(
    next(body).getAttribute("aria-disabled"),
    "true",
    "spaces are not an answer",
  );
  fireEvent.change(body.getByLabelText("Where you live"), {
    target: { value: "Alexandra" },
  });
  assert.equal(next(body).getAttribute("aria-disabled"), null);
  fireEvent.click(next(body));
  assert.equal(seen.next, 1);
});

test("Zulu then English post speaks ['zu','en'], and a second tap takes a language off", async () => {
  const { body, fireEvent, seen } = await draw({
    ...emptyApplyForm("/join"),
    name: "Nandi P.",
    cell: "073 555 0118",
    area: "Alexandra",
  });
  fireEvent.click(body.getByRole("button", { name: "Zulu" }));
  fireEvent.click(body.getByRole("button", { name: "English" }));
  fireEvent.click(body.getByRole("button", { name: "10 to 20" }));
  assert.deepEqual(applyRequest(seen.vm), {
    name: "Nandi P.",
    cell: "073 555 0118",
    area: "Alexandra",
    speaks: ["zu", "en"],
    hoursPerWeek: "10_to_20",
  });
  fireEvent.click(body.getByRole("button", { name: "Zulu" }));
  assert.deepEqual(seen.vm.speaks, ["en"]);
  assert.equal(
    body.getByRole("button", { name: "Zulu" }).getAttribute("aria-pressed"),
    "false",
  );
});

test("the hour choices are Under 10, 10 to 20 and Over 20, one at a time, and map to the server's words", async () => {
  const { body, fireEvent, seen } = await draw(fixture);
  const labels = ["Under 10", "10 to 20", "Over 20"];
  for (const [index, label] of labels.entries()) {
    fireEvent.click(body.getByRole("button", { name: label }));
    assert.deepEqual(
      labels.map((l) =>
        body.getByRole("button", { name: l }).getAttribute("aria-pressed"),
      ),
      labels.map((_, i) => String(i === index)),
    );
  }
  assert.equal(seen.vm.hours, "over_20");
  assert.equal(
    applyRequest({ ...fixture, hours: null }).hoursPerWeek,
    undefined,
    "no hours picked, none posted",
  );
});

test("while the request is on its way Next shows the loading look and a second tap posts nothing", async () => {
  const { body, fireEvent, seen } = await draw({ ...fixture, sending: true });
  assert.equal(next(body).getAttribute("aria-busy"), "true");
  fireEvent.click(next(body));
  assert.equal(seen.next, 0);
  assert.equal(canGoNext(fixture), true);
  assert.equal(canGoNext(sendStarted(fixture)), false);
});

test("while the request is on its way the fields and the pills are locked", async () => {
  const { body, fireEvent, seen } = await draw({ ...fixture, sending: true });
  for (const label of ["Name", "WhatsApp number", "Where you live"]) {
    assert.equal(
      (body.getByLabelText(label) as HTMLInputElement).disabled,
      true,
      `${label} is locked while sending`,
    );
  }
  const zulu = body.getByRole("button", { name: "Zulu" });
  assert.equal(zulu.getAttribute("aria-disabled"), "true");
  fireEvent.click(zulu);
  assert.deepEqual(
    seen.vm.speaks,
    fixture.speaks,
    "a pill tap while sending changes nothing",
  );
});

test("Other posts as the word other: a marker, not a language code", async () => {
  const { body, fireEvent, seen } = await draw({
    ...emptyApplyForm("/join"),
    name: "Nandi P.",
    cell: "073 555 0118",
    area: "Alexandra",
  });
  fireEvent.click(body.getByRole("button", { name: "Other" }));
  fireEvent.click(body.getByRole("button", { name: "Zulu" }));
  assert.deepEqual(applyRequest(seen.vm).speaks, ["other", "zu"]);
});

test("a failed request shows its own sentence, keeps the answers, and typing clears it", async () => {
  const { body, fireEvent } = await draw(
    sendFailed(fixture, { status: 403, code: "apply_closed" }),
  );
  assert.equal(
    body
      .getByRole("alert")
      .textContent?.includes("We only take people we invite right now."),
    true,
  );
  assert.equal(
    (body.getByLabelText("Name") as HTMLInputElement).value,
    "Nandi P.",
  );
  assert.equal(
    next(body).getAttribute("aria-disabled"),
    null,
    "the person can try again",
  );
  fireEvent.change(body.getByLabelText("Name"), { target: { value: "Nandi" } });
  assert.equal(
    body.queryByRole("alert"),
    null,
    "an edit takes the sentence away",
  );
});

test("each failure has its own sentence: closed, too soon, anything else", async () => {
  const { render, within } = await testing();
  const { ApplyFormScreen } = await import("./ApplyForm.tsx");
  const view = render(
    <ApplyFormScreen
      vm={sendFailed(fixture, { status: 409, code: "too_soon" })}
    />,
  );
  const body = within(document.body);
  assert.ok(body.getByText("You cannot apply again yet."));
  view.rerender(
    <ApplyFormScreen
      vm={sendFailed(fixture, { status: 0, code: "network" })}
    />,
  );
  assert.ok(
    body.getByText("That did not send. Check your connection and try again."),
  );
  view.rerender(
    <ApplyFormScreen
      vm={sendFailed(fixture, { status: 500, code: "http_500" })}
    />,
  );
  assert.ok(
    body.getByText("That did not send. Check your connection and try again."),
  );
  view.rerender(
    <ApplyFormScreen
      vm={sendFailed(fixture, { status: 403, code: "apply_closed" })}
    />,
  );
  assert.ok(body.getByText("We only take people we invite right now."));
  assert.equal(
    sendFailed(sendStarted(fixture), { status: 0, code: "network" }).sending,
    false,
    "a failure ends the loading look",
  );
});

test("a new view model changes the page (nothing is seeded once)", async () => {
  const { body, rerender } = await draw(fixture);
  const { ApplyFormScreen } = await import("./ApplyForm.tsx");
  rerender(
    <ApplyFormScreen
      vm={{
        ...fixture,
        name: "Thabo M.",
        speaks: ["xh"],
        hours: "over_20",
        backHref: "/join",
      }}
    />,
  );
  assert.equal(
    (body.getByLabelText("Name") as HTMLInputElement).value,
    "Thabo M.",
  );
  assert.equal(
    body.getByRole("button", { name: "English" }).getAttribute("aria-pressed"),
    "false",
  );
  assert.equal(
    body.getByRole("button", { name: "Xhosa" }).getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    body.getByRole("button", { name: "Over 20" }).getAttribute("aria-pressed"),
    "true",
  );
});

test("the back arrow is a link to vm.backHref and calls onBack", async () => {
  const { render, within, fireEvent } = await testing();
  const { ApplyFormScreen } = await import("./ApplyForm.tsx");
  const clicks: string[] = [];
  render(
    <ApplyFormScreen
      vm={fixture}
      onBack={(event) => {
        clicks.push(event.type);
        event.preventDefault();
      }}
    />,
  );
  const arrow = within(document.body).getByRole("link", { name: "Back" });
  assert.equal(arrow.getAttribute("href"), "/join");
  fireEvent.click(arrow);
  assert.deepEqual(clicks, ["click"]);
});
