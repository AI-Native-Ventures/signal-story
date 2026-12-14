// Start from the website behaviour (client/Start, StartUsed, Verify, VerifyWrong, Building): Send my two codes waits for
// the required fields, Build my free preview waits for both codes (and for a refused one to change), tries left read
// 2, 1 and "send a new code", the used-number card names the business only when the view model does, and "See the
// message you will get" opens the WhatsApp mock. The pixels and the exact copy are checked by
// `pnpm -C portals/client test:screens`; this file checks what a picture cannot.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { BuildingVm } from "./Building.vm.ts";
import type { StartVm } from "./Start.vm.ts";
import type { StartUsedVm } from "./StartUsed.vm.ts";
import type { VerifyVm } from "./Verify.vm.ts";
import type { VerifyWrongVm } from "./VerifyWrong.vm.ts";

const fixtureDir = path.resolve(
  import.meta.dirname,
  "../../../../ui-refs/fixtures/client",
);
const read = <T,>(name: string): T =>
  JSON.parse(readFileSync(path.join(fixtureDir, `${name}.json`), "utf8"));
const start = read<StartVm>("Start");
const used = read<StartUsedVm>("StartUsed");
const verify = read<VerifyVm>("Verify");
const wrong = read<VerifyWrongVm>("VerifyWrong");
const building = read<BuildingVm>("Building");

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    window: dom.window,
    HTMLElement: dom.window.HTMLElement,
    Node: dom.window.Node,
    KeyboardEvent: dom.window.KeyboardEvent,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  return {
    createElement,
    ...rtl,
    StartScreen: (await import("./Start.tsx")).StartScreen,
    StartUsedScreen: (await import("./StartUsed.tsx")).StartUsedScreen,
    VerifyScreen: (await import("./Verify.tsx")).VerifyScreen,
    VerifyWrongScreen: (await import("./VerifyWrong.tsx")).VerifyWrongScreen,
    BuildingScreen: (await import("./Building.tsx")).BuildingScreen,
  };
}

/** The boxes of the nth code group, as inputs. */
const group = (name: string) =>
  Array.from(
    document.querySelectorAll<HTMLInputElement>(
      `[role="group"][aria-label="${name}"] input`,
    ),
  );
const digits = (name: string) => group(name).map((box) => box.value);
const paste = (
  fireEvent: typeof import("@testing-library/react").fireEvent,
  name: string,
  text: string,
) =>
  fireEvent.paste(group(name)[0] as HTMLInputElement, {
    clipboardData: { getData: () => text },
  });

test("start: Send my two codes waits for the five required fields, and sends them trimmed", async () => {
  const { createElement, render, within, fireEvent, StartScreen } =
    await tools();
  const sent: unknown[] = [];
  render(
    createElement(StartScreen, {
      vm: start,
      onSend: (fields: unknown) => sent.push(fields),
    }),
  );
  const body = within(document.body);
  const send = () => body.getByRole("button", { name: "Send my two codes" });
  const field = (label: string) =>
    body.getByLabelText(label) as HTMLInputElement;

  assert.notEqual(
    send().getAttribute("aria-disabled"),
    "true",
    "the board's values are all filled in",
  );
  fireEvent.change(field("Area"), { target: { value: "   " } });
  assert.equal(send().getAttribute("aria-disabled"), "true");
  fireEvent.click(send());
  assert.deepEqual(sent, [], "a blank required field blocks the send");

  fireEvent.change(field("Area"), { target: { value: " Tembisa " } });
  fireEvent.change(field("Facebook page or Google link, if you have one"), {
    target: { value: " https://facebook.com/x " },
  });
  fireEvent.click(send());
  assert.deepEqual(sent, [
    {
      businessName: "Kasi Coals",
      kind: "Shisa nyama",
      area: "Tembisa",
      phone: "082 555 0142",
      email: "thabo@example.com",
      link: "https://facebook.com/x",
    },
  ]);
});

test("start: the link is optional, and a new view model replaces what was typed", async () => {
  const { createElement, render, within, fireEvent, StartScreen } =
    await tools();
  const view = render(createElement(StartScreen, { vm: start }));
  const body = within(document.body);
  assert.notEqual(
    body
      .getByRole("button", { name: "Send my two codes" })
      .getAttribute("aria-disabled"),
    "true",
  );
  const name = () => body.getByLabelText("Business name") as HTMLInputElement;
  fireEvent.change(name(), { target: { value: "Typed" } });
  assert.equal(name().value, "Typed");
  view.rerender(
    createElement(StartScreen, {
      vm: { fields: { ...start.fields, businessName: "Mama Zodwa Hair" } },
    }),
  );
  assert.equal(name().value, "Mama Zodwa Hair");
  view.rerender(
    createElement(StartScreen, { vm: { ...start, problem: { email: true } } }),
  );
  assert.ok(body.getByText("Check this email address. It looks unfinished."));
});

test("start used: the card names the business only when the view model carries it", async () => {
  const { createElement, render, within, StartUsedScreen } = await tools();
  const view = render(createElement(StartUsedScreen, { vm: used }));
  const body = within(document.body);
  assert.ok(
    body.getByText(
      "This WhatsApp number was used for Kasi Coals on 2 December. We only make one free preview for each number and email.",
    ),
  );
  // Anyone but the device that asked first: no name in the view model, so the card shows the date only.
  const { businessName: _name, ...dateOnly } = used.used;
  view.rerender(
    createElement(StartUsedScreen, { vm: { ...used, used: dateOnly } }),
  );
  assert.ok(
    body.getByText(
      "This WhatsApp number was used on 2 December. We only make one free preview for each number and email.",
    ),
  );
  assert.equal(
    document.body.textContent?.includes("for Kasi Coals on"),
    false,
    "the earlier name is nowhere in the card",
  );
});

test("start used: the actions do what they say, and Send my two codes is off", async () => {
  const { createElement, render, within, fireEvent, StartUsedScreen } =
    await tools();
  let again = 0;
  render(
    createElement(StartUsedScreen, {
      vm: used,
      onResendLink: () => (again += 1),
    }),
  );
  const body = within(document.body);
  fireEvent.click(
    body.getByRole("button", { name: "Send me my preview link again" }),
  );
  assert.equal(again, 1);
  assert.equal(
    body
      .getByRole("button", { name: "Send my two codes" })
      .getAttribute("aria-disabled"),
    "true",
  );
  assert.equal(
    body
      .getByRole("link", { name: "It is a different business. Talk to us" })
      .getAttribute("href"),
    "/talk",
  );
  assert.ok(body.getByText("Already used for a preview"));
  assert.ok(body.getByText("Check this email address. It looks unfinished."));
  assert.equal(
    body.getByRole("alert").textContent?.includes("You already have a preview"),
    true,
  );
});

test("verify: Build my free preview is disabled until both groups have 6 digits", async () => {
  const { createElement, render, within, fireEvent, VerifyScreen } =
    await tools();
  const built: unknown[] = [];
  render(
    createElement(VerifyScreen, {
      vm: verify,
      onBuild: (codes: unknown) => built.push(codes),
    }),
  );
  const body = within(document.body);
  const build = () =>
    body.getByRole("button", { name: "Build my free preview" });

  assert.deepEqual(digits("Code from WhatsApp"), [
    "4",
    "8",
    "2",
    "9",
    "1",
    "3",
  ]);
  assert.deepEqual(digits("Code from your email"), ["7", "3", "", "", "", ""]);
  assert.equal(
    build().getAttribute("aria-disabled"),
    "true",
    "the email code has 2 of 6 digits",
  );
  fireEvent.click(build());
  assert.deepEqual(built, []);

  paste(fireEvent, "Code from your email", "731188");
  assert.deepEqual(digits("Code from your email"), [
    "7",
    "3",
    "1",
    "1",
    "8",
    "8",
  ]);
  assert.notEqual(build().getAttribute("aria-disabled"), "true");
  fireEvent.click(build());
  assert.deepEqual(built, [{ whatsapp: "482913", email: "731188" }]);
});

test("verify: a confirmed group is locked and says Confirmed, and the other offers Send it again", async () => {
  const { createElement, render, within, fireEvent, VerifyScreen } =
    await tools();
  let again = 0;
  const completed: unknown[] = [];
  render(
    createElement(VerifyScreen, {
      vm: verify,
      onSendAgain: () => (again += 1),
      onCodeComplete: (channel: string, code: string) =>
        completed.push([channel, code]),
    }),
  );
  const body = within(document.body);
  assert.equal(body.getAllByText("Confirmed").length, 1);
  paste(fireEvent, "Code from WhatsApp", "111111");
  assert.deepEqual(
    digits("Code from WhatsApp"),
    ["4", "8", "2", "9", "1", "3"],
    "a confirmed code cannot be changed",
  );
  fireEvent.click(body.getByRole("button", { name: "Send it again" }));
  assert.equal(again, 1);
  assert.ok(body.getByText("Codes last 10 minutes."));
  paste(fireEvent, "Code from your email", "731188");
  assert.deepEqual(
    completed,
    [["email", "731188"]],
    "a sixth digit tells the caller which group is complete",
  );
  assert.equal(
    body
      .getByRole("link", { name: "Change my number or email" })
      .getAttribute("href"),
    "/start",
  );
});

test("verify wrong: triesLeft 2, 1 and 0 say 2 tries left, 1 try left and that a new code is needed", async () => {
  const { createElement, render, within, VerifyWrongScreen } = await tools();
  const view = render(createElement(VerifyWrongScreen, { vm: wrong }));
  const body = within(document.body);
  assert.ok(body.getByText("That code is not right. 2 tries left."));
  view.rerender(
    createElement(VerifyWrongScreen, { vm: { ...wrong, triesLeft: 1 } }),
  );
  assert.ok(body.getByText("That code is not right. 1 try left."));
  view.rerender(
    createElement(VerifyWrongScreen, { vm: { ...wrong, triesLeft: 0 } }),
  );
  assert.ok(
    body.getByText("That code is not right. Send a new code to try again."),
  );
  assert.equal(body.queryByText(/tries left/), null);
  // The refused group's boxes are marked invalid and point at the message.
  assert.ok(
    group("Code from your email").every(
      (box) => box.getAttribute("aria-invalid") === "true",
    ),
  );
  assert.ok(
    group("Code from WhatsApp").every(
      (box) => box.getAttribute("aria-invalid") !== "true",
    ),
  );
});

test("verify wrong: the way on names the refused code, Build waits for a changed code", async () => {
  const { createElement, render, within, fireEvent, VerifyWrongScreen } =
    await tools();
  const sentNew: string[] = [];
  const built: unknown[] = [];
  const view = render(
    createElement(VerifyWrongScreen, {
      vm: wrong,
      onSendNew: (channel: string) => sentNew.push(channel),
      onBuild: (codes: unknown) => built.push(codes),
    }),
  );
  const body = within(document.body);
  const build = () =>
    body.getByRole("button", { name: "Build my free preview" });

  fireEvent.click(body.getByRole("button", { name: "Send a new email code" }));
  assert.deepEqual(sentNew, ["email"]);
  assert.equal(
    build().getAttribute("aria-disabled"),
    "true",
    "six digits, but the refused ones are still there",
  );
  fireEvent.click(build());
  assert.deepEqual(built, []);

  // Typing a different code clears the message about the old digits and lets Build through.
  paste(fireEvent, "Code from your email", "555555");
  assert.equal(body.queryByText(/That code is not right/), null);
  assert.notEqual(build().getAttribute("aria-disabled"), "true");
  fireEvent.click(build());
  assert.deepEqual(built, [{ whatsapp: "482913", email: "555555" }]);

  // The other channel: its own button, its own words.
  view.rerender(
    createElement(VerifyWrongScreen, {
      vm: {
        ...wrong,
        wrong: "whatsapp",
        whatsapp: { code: "999999", confirmed: false },
        emailCode: { code: "731188", confirmed: true },
      },
      onSendNew: (channel: string) => sentNew.push(channel),
    }),
  );
  fireEvent.click(
    body.getByRole("button", { name: "Send a new WhatsApp code" }),
  );
  assert.deepEqual(sentNew, ["email", "whatsapp"]);
});

test("building: three steps from the view model, and the wrong-number link goes to Start", async () => {
  const { createElement, render, within, BuildingScreen } = await tools();
  const view = render(createElement(BuildingScreen, { vm: building }));
  const body = within(document.body);
  const steps = within(
    body.getByRole("list", { name: "What happens next" }),
  ).getAllByRole("listitem");
  assert.equal(steps.length, 3);
  assert.ok(steps[0]?.textContent?.includes("Kasi Coals, Tembisa."));
  assert.ok(
    steps[1]?.textContent?.includes("Designing your website and 7 posts"),
  );
  assert.ok(steps[2]?.textContent?.includes("On 082 555 0142."));
  assert.equal(
    steps[1]?.querySelector('[aria-current="step"]') !== null,
    true,
    "step 2 is the current one",
  );
  assert.equal(
    body
      .getByRole("link", { name: "Wrong number? Change it" })
      .getAttribute("href"),
    "/start",
  );
  view.rerender(
    createElement(BuildingScreen, {
      vm: { ...building, posts: 5, phone: "071 000 1111" },
    }),
  );
  assert.ok(body.getByText("Designing your website and 5 posts"));
  assert.ok(body.getByText("On 071 000 1111. One tap, no password."));
  view.rerender(
    createElement(BuildingScreen, { vm: { ...building, posts: 1 } }),
  );
  assert.ok(body.getByText("Designing your website and 1 post"));
  assert.equal(body.queryByText(/and 1 posts/), null, "never '1 posts'");
});

test("building: See the message you will get opens the WhatsApp mock, and Close closes it", async () => {
  const { createElement, render, within, fireEvent, BuildingScreen } =
    await tools();
  render(createElement(BuildingScreen, { vm: building }));
  const body = within(document.body);
  assert.equal(
    body.queryByRole("img", { name: /A WhatsApp message from Signal Story/ }),
    null,
    "closed at first",
  );
  fireEvent.click(
    body.getByRole("button", { name: "See the message you will get" }),
  );
  assert.ok(
    body.getByRole("img", { name: /A WhatsApp message from Signal Story/ }),
    "the library mock is on screen",
  );
  assert.ok(
    body.getByText(
      "Your free website preview is ready. Tap the link to see it.",
    ),
  );
  fireEvent.click(body.getByRole("button", { name: "Close" }));
  assert.equal(
    body.queryByRole("img", { name: /A WhatsApp message from Signal Story/ }),
    null,
  );
});
