// P5-T17: the Invite dialog. The fields and switches as drawn, a name and a number needed, both switches off by default, what
// is typed kept until the model's draft really changes, Send once at a time, and the apply link copied.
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
const fromFixture = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

async function emptyVm() {
  const { emptyDraft } = await import("./Invite.vm.ts");
  const vm = fromFixture("Invite");
  vm.draft = emptyDraft();
  return vm;
}

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { InviteScreen } = await import("./Invite.tsx");
  const make = (p) =>
    createElement(InviteScreen, { vm: fromFixture("Invite"), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const field = (t, label) => t.screen.getByLabelText(label);
const send = (t) =>
  t.screen.getByRole("button", { name: "Send invite on WhatsApp" });

test("as drawn: the three fields filled, Skip the voice note off, Skip the waiting list on, the apply link", async () => {
  const t = await show();
  assert.equal(field(t, "Name").value, "Zanele D.");
  assert.equal(field(t, "WhatsApp number").value, "072 555 0164");
  assert.equal(field(t, "Area").value, "Katlehong");
  assert.equal(
    t.screen
      .getByRole("switch", { name: "Skip the voice note" })
      .getAttribute("aria-checked"),
    "false",
  );
  assert.equal(
    t.screen
      .getByRole("switch", { name: "Skip the waiting list" })
      .getAttribute("aria-checked"),
    "true",
  );
  const text = document.body.textContent;
  for (const word of [
    "Entrepreneurs",
    "Invite an entrepreneur",
    "Apply page, open to anyone",
    "signalstory.co.za/join",
  ]) {
    assert.ok(text.includes(word), word);
  }
  assert.equal(
    t.screen.getByRole("heading", { level: 2 }).textContent,
    "Invite an entrepreneur",
  );
});

test("a new invite: both switches start off, and Send waits for a name and a number", async () => {
  const t = await show({ vm: await emptyVm() });
  for (const name of ["Skip the voice note", "Skip the waiting list"]) {
    assert.equal(
      t.screen.getByRole("switch", { name }).getAttribute("aria-checked"),
      "false",
      name,
    );
  }
  assert.equal(send(t).getAttribute("aria-disabled"), "true");
  t.fireEvent.change(field(t, "Name"), { target: { value: "Zanele D." } });
  assert.equal(send(t).getAttribute("aria-disabled"), "true");
  t.fireEvent.change(field(t, "WhatsApp number"), { target: { value: "   " } });
  assert.equal(send(t).getAttribute("aria-disabled"), "true");
  t.fireEvent.change(field(t, "WhatsApp number"), {
    target: { value: "072 555 0164" },
  });
  assert.equal(send(t).getAttribute("aria-disabled"), null);
  // The area is not needed.
  assert.equal(field(t, "Area").value, "");
});

test("a disabled Send posts nothing", async () => {
  const posts = [];
  const t = await show({ vm: await emptyVm(), onSend: (d) => posts.push(d) });
  t.fireEvent.click(send(t));
  assert.deepEqual(posts, []);
});

test("the switches turn on and off", async () => {
  const t = await show({ vm: await emptyVm() });
  const voice = t.screen.getByRole("switch", { name: "Skip the voice note" });
  t.fireEvent.click(voice);
  assert.equal(voice.getAttribute("aria-checked"), "true");
  t.fireEvent.click(voice);
  assert.equal(voice.getAttribute("aria-checked"), "false");
});

test("Send posts once with everything typed and both switches, however many times it is pressed", async () => {
  const posts = [];
  let finish;
  const t = await show({
    vm: await emptyVm(),
    onSend: (draft) => {
      posts.push(draft);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  t.fireEvent.change(field(t, "Name"), { target: { value: "Zanele D." } });
  t.fireEvent.change(field(t, "WhatsApp number"), {
    target: { value: "072 555 0164" },
  });
  t.fireEvent.change(field(t, "Area"), { target: { value: "Katlehong" } });
  t.fireEvent.click(
    t.screen.getByRole("switch", { name: "Skip the waiting list" }),
  );
  t.fireEvent.click(send(t));
  t.fireEvent.click(send(t));
  assert.deepEqual(posts, [
    {
      name: "Zanele D.",
      whatsapp: "072 555 0164",
      area: "Katlehong",
      skipVoiceNote: false,
      skipWaitingList: true,
    },
  ]);
  assert.equal(send(t).getAttribute("aria-busy"), "true");
  await t.act(async () => {
    finish();
  });
  assert.equal(send(t).getAttribute("aria-busy"), null);
});

test("a send that fails says so and keeps what was typed", async () => {
  const error = console.error;
  console.error = () => {};
  try {
    const t = await show({
      onSend: async () => {
        throw new Error("no");
      },
    });
    t.fireEvent.click(send(t));
    await t.act(async () => {});
    assert.ok(
      document.body.textContent.includes("The invite was not sent. Try again."),
    );
    assert.equal(field(t, "Name").value, "Zanele D.");
  } finally {
    console.error = error;
  }
});

test("what is typed stays when the same draft comes again, and starts again when the model's draft changes", async () => {
  const t = await show();
  t.fireEvent.change(field(t, "Name"), { target: { value: "Zanele Dube" } });
  t.rerender({ vm: fromFixture("Invite") });
  assert.equal(field(t, "Name").value, "Zanele Dube");
  const vm = fromFixture("Invite");
  vm.draft.name = "Musa T.";
  t.rerender({ vm });
  assert.equal(field(t, "Name").value, "Musa T.");
});

test("Copy link asks once, then says the link is copied; a failure says so", async () => {
  let asks = 0;
  let finish;
  const t = await show({
    onCopyLink: () => {
      asks += 1;
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const button = t.screen.getByRole("button", { name: "Copy link" });
  t.fireEvent.click(button);
  t.fireEvent.click(button);
  assert.equal(asks, 1);
  await t.act(async () => {
    finish();
  });
  assert.ok(t.screen.getByRole("button", { name: "Link copied" }));
});

test("a copy that fails says so", async () => {
  const error = console.error;
  console.error = () => {};
  try {
    const t = await show({
      onCopyLink: async () => {
        throw new Error("no");
      },
    });
    t.fireEvent.click(t.screen.getByRole("button", { name: "Copy link" }));
    await t.act(async () => {});
    assert.ok(
      document.body.textContent.includes("The link was not copied. Try again."),
    );
    assert.ok(t.screen.getByRole("button", { name: "Copy link" }));
  } finally {
    console.error = error;
  }
});

test("Cancel reports; a modified click is left to the browser", async () => {
  const log = [];
  const t = await show({ onCancel: () => log.push("cancel") });
  const cancel = t.screen.getByRole("link", { name: "Cancel" });
  t.fireEvent.click(cancel);
  t.fireEvent.click(cancel, { ctrlKey: true });
  assert.deepEqual(log, ["cancel"]);
});

test("canSend and emptyDraft", async () => {
  const { canSend, emptyDraft } = await import("./Invite.vm.ts");
  assert.deepEqual(emptyDraft(), {
    name: "",
    whatsapp: "",
    area: "",
    skipVoiceNote: false,
    skipWaitingList: false,
  });
  assert.equal(canSend(emptyDraft()), false);
  assert.equal(canSend({ ...emptyDraft(), name: "A" }), false);
  assert.equal(canSend({ ...emptyDraft(), name: "A", whatsapp: "1" }), true);
  assert.equal(canSend({ ...emptyDraft(), name: " ", whatsapp: "1" }), false);
});
