// P1-T17: the WhatsApp Business connection pages in a DOM (jsdom + @testing-library/react). The boards are checked pixel for
// pixel by `pnpm -C desktop test:screens --grep ConnWhatsApp`; these tests click, type and read the words. Every test fails
// when the wiring it names is removed. Colony's endpoints are plain fakes: no network.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixtureOf = (name) =>
  JSON.parse(
    readFileSync(
      path.resolve(here, `../../../../ui-refs/fixtures/admin/${name}.json`),
      "utf8",
    ),
  );
const whatsapp = fixtureOf("ConnWhatsApp");
const add = fixtureOf("ConnWhatsAppAdd");

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let React;
let Query;
let mod;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  rtl = await import("@testing-library/react");
  React = await import("react");
  Query = await import("@tanstack/react-query");
  mod = {
    ...(await import("./ConnWhatsApp.tsx")),
    ...(await import("./ConnWhatsApp.vm.ts")),
    ...(await import("./ConnWhatsAppAdd.tsx")),
    ...(await import("./ConnWhatsAppAdd.vm.ts")),
    ...(await import("../connections/ConnWhatsAppPages.tsx")),
    ...(await import("../connections/ConnectionsServices.tsx")),
  };
});

const clients = [];
afterEach(() => {
  rtl.cleanup();
  for (const client of clients.splice(0)) client.clear();
});
after(() => dom.window.close());

const h = (...args) => React.createElement(...args);
const show = (vm, props = {}) =>
  rtl.render(h(mod.ConnWhatsAppScreen, { vm, ...props }));
const showAdd = (vm, props = {}) =>
  rtl.render(h(mod.ConnWhatsAppAddScreen, { vm, ...props }));

// ---- The WhatsApp page ---------------------------------------------------------------------------------------------

test("WhatsApp: the board's words, figures, numbers and rules", () => {
  const { container } = show(whatsapp);
  const text = container.textContent;
  for (const word of [
    "WhatsApp Business",
    "Connected",
    "Numbers",
    "New chats allowed a day",
    "[META LIMIT]",
    "Set by Meta, grows with good quality",
    "Quality",
    "High",
    "Last message in",
    "2 min ago",
    "Setup",
    "Meta business account verified",
    "Templates",
    "6 approved, 1 in review",
    "Card on file with Meta for message fees",
    "Number 1",
    "Signal Story",
    "Horizon Labs",
    "Our cap",
    "Sent today",
    "Who can send",
    "First offers",
    "Messenger, after you approve the list",
    "The server only",
    "Nobody. Chat stays in the app.",
  ]) {
    assert.ok(text.includes(word), word);
  }
});

test("WhatsApp: Send a test message, Add a number and a row's Open call the page", () => {
  const calls = [];
  show(whatsapp, {
    onSendTest: () => calls.push("test"),
    onAdd: () => calls.push("add"),
    onOpenNumber: (id) => calls.push(`open:${id}`),
  });
  rtl.fireEvent.click(
    rtl.screen.getByRole("button", { name: "Send a test message" }),
  );
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Add a number" }));
  const opens = rtl.screen.getAllByRole("button", { name: "Open" });
  assert.equal(opens.length, 2);
  rtl.fireEvent.click(opens[1]);
  assert.deepEqual(calls, ["test", "add", "open:n2"]);
});

test("WhatsApp: a number whose quality is low says so, and a problem is worded", () => {
  const vm = {
    ...whatsapp,
    status: "needs_attention",
    errorCode: "quality_red",
    quality: "low",
    numbers: [{ ...whatsapp.numbers[0], quality: "low" }],
  };
  const { container } = show(vm);
  assert.ok(container.textContent.includes("A number's quality is red."));
  assert.ok(container.textContent.includes("Low"));
  assert.ok(!container.textContent.includes("Connected"));
});

test("WhatsApp: a setup item that is not done is not ticked", () => {
  const vm = {
    ...whatsapp,
    setup: [{ id: "messages", label: "Messages reach us", done: false }],
  };
  show(vm);
  assert.equal(rtl.screen.queryAllByRole("img", { name: "Done" }).length, 0);
  show(whatsapp);
  assert.ok(rtl.screen.getAllByRole("img", { name: "Done" }).length >= 7);
});

test("WhatsApp: quality words from Meta, and the worst of several numbers", () => {
  assert.equal(mod.qualityFromMeta("GREEN"), "high");
  assert.equal(mod.qualityFromMeta("yellow"), "medium");
  assert.equal(mod.qualityFromMeta("RED"), "low");
  assert.equal(mod.qualityFromMeta(undefined), "unknown");
  assert.equal(mod.worstQuality(["high", "medium"]), "medium");
  assert.equal(mod.worstQuality(["high", "low", "medium"]), "low");
  assert.equal(mod.worstQuality([]), "unknown");
});

test("WhatsApp: the page's top comes from the relay row and the check's numbers", () => {
  const vm = mod.connWhatsAppVmFromRow(
    {
      kind: "whatsapp_business",
      status: "needs_attention",
      lastErrorCode: "webhook_silent",
      detail: {
        numbers: [
          { id: "a", quality: "green" },
          { id: "b", quality: "yellow" },
        ],
      },
    },
    {
      newChatsPerDay: "250",
      setup: [],
      numbers: whatsapp.numbers,
      whoCanSend: [],
    },
  );
  assert.equal(vm.status, "needs_attention");
  assert.equal(vm.errorCode, "webhook_silent");
  assert.equal(vm.quality, "medium");
  assert.equal(vm.numbersCount, 2);
});

// ---- Add a number -------------------------------------------------------------------------------------------------

test("Add: the board's words and the four steps in order", () => {
  const { container } = showAdd(add);
  const text = container.textContent;
  for (const word of [
    "WhatsApp Business",
    "Add a WhatsApp number",
    "Sign in with Facebook",
    "Pick the business",
    "Verify the number",
    "Test message",
    "Name people see",
    "Send the code by",
    "SMS",
    "Phone call",
    "This number is not used in the WhatsApp app on a phone",
    "It can receive an SMS or a call right now",
    "Back",
    "Send the code",
  ]) {
    assert.ok(text.includes(word), word);
  }
  const steps = rtl.screen.getAllByRole("listitem");
  const current = steps.filter(
    (li) => li.getAttribute("aria-current") === "step",
  );
  assert.equal(current.length, 1);
  assert.ok(current[0].textContent.includes("Verify the number"));
});

test("Add: a number that cannot be right is refused before anything is sent", () => {
  const sent = [];
  showAdd(add, { onSendCode: (draft) => sent.push(draft) });
  rtl.fireEvent.change(rtl.screen.getByLabelText("Number"), {
    target: { value: "12" },
  });
  rtl.fireEvent.click(
    rtl.screen.getByRole("button", { name: "Send the code" }),
  );
  assert.deepEqual(sent, []);
  assert.ok(
    rtl.screen.getByText(
      "Type the number with its country code, for example +27 60 000 0000.",
    ),
  );
});

test("Add: an empty name is refused", () => {
  const sent = [];
  showAdd(add, { onSendCode: (draft) => sent.push(draft) });
  rtl.fireEvent.change(rtl.screen.getByLabelText("Number"), {
    target: { value: "+27 60 000 0000" },
  });
  rtl.fireEvent.change(rtl.screen.getByLabelText("Name people see"), {
    target: { value: "  " },
  });
  rtl.fireEvent.click(
    rtl.screen.getByRole("button", { name: "Send the code" }),
  );
  assert.deepEqual(sent, []);
  assert.ok(rtl.screen.getByText("Type the name people will see."));
});

test("Add: Send the code hands over the number, the name and how to send it", () => {
  const sent = [];
  showAdd(add, { onSendCode: (draft) => sent.push(draft) });
  rtl.fireEvent.change(rtl.screen.getByLabelText("Number"), {
    target: { value: "+27 60 000 0000" },
  });
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Phone call" }));
  rtl.fireEvent.click(
    rtl.screen.getByRole("button", { name: "Send the code" }),
  );
  assert.deepEqual(sent, [
    { number: "+27 60 000 0000", name: "Signal Story", method: "call" },
  ]);
});

test("Add: SMS is pressed at first, and choosing Phone call moves it", () => {
  showAdd(add);
  const sms = rtl.screen.getByRole("button", { name: "SMS" });
  const call = rtl.screen.getByRole("button", { name: "Phone call" });
  assert.equal(sms.getAttribute("aria-pressed"), "true");
  rtl.fireEvent.click(call);
  assert.equal(call.getAttribute("aria-pressed"), "true");
  assert.equal(sms.getAttribute("aria-pressed"), "false");
});

test("Add: Back calls the page, and a refusal from the relay shows under the number", () => {
  let back = 0;
  const view = showAdd(add, { onBack: () => back++ });
  rtl.fireEvent.click(rtl.screen.getByRole("link", { name: "Back" }));
  assert.equal(back, 1);
  view.rerender(
    h(mod.ConnWhatsAppAddScreen, {
      vm: { ...add, numberError: "Meta says this number is already in use." },
      onBack: () => back++,
    }),
  );
  assert.ok(rtl.screen.getByText("Meta says this number is already in use."));
});

test("Add: a new view model replaces what the fields show", () => {
  const view = showAdd(add);
  view.rerender(
    h(mod.ConnWhatsAppAddScreen, {
      vm: {
        ...add,
        number: "+27 82 111 2222",
        name: "Horizon Labs",
        method: "call",
      },
    }),
  );
  assert.equal(rtl.screen.getByLabelText("Number").value, "+27 82 111 2222");
  assert.equal(
    rtl.screen.getByLabelText("Name people see").value,
    "Horizon Labs",
  );
  assert.equal(
    rtl.screen
      .getByRole("button", { name: "Phone call" })
      .getAttribute("aria-pressed"),
    "true",
  );
});

test("Add: canSendCode accepts 8 to 15 digits and a name of at most 100 letters", () => {
  const ok = { number: "+27 60 000 0000", name: "A", method: "sms" };
  assert.equal(mod.canSendCode(ok), true);
  assert.equal(mod.canSendCode({ ...ok, number: "1234567" }), false);
  assert.equal(mod.canSendCode({ ...ok, number: "1234567890123456" }), false);
  assert.equal(mod.canSendCode({ ...ok, number: "+27 60 abc 0000" }), false);
  assert.equal(mod.canSendCode({ ...ok, name: "" }), false);
  assert.equal(mod.canSendCode({ ...ok, name: "x".repeat(101) }), false);
});

// ---- The pages the routes mount -----------------------------------------------------------------------------------

function mount(api) {
  const client = new Query.QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  clients.push(client);
  const ui = (Page, props = {}) =>
    h(
      Query.QueryClientProvider,
      { client },
      h(
        mod.ConnectionsServicesProvider,
        { value: { api, openExternal: () => {} } },
        h(Page, props),
      ),
    );
  return { client, ui };
}

const row = (status, extra = {}) => ({
  kind: "whatsapp_business",
  status,
  lastErrorCode: null,
  detail: null,
  ...extra,
});

const overview = {
  numbers: [
    {
      id: "c1",
      verifiedName: "Signal Story",
      quality: "GREEN",
      dailyNewChatCap: 30,
      sentToday: 4,
    },
  ],
  lastMessageMinutesAgo: 2,
  newChatsPerDay: "250",
};

test("WhatsApp page: numbers and caps come from Colony's overview, the badge from the relay's row", async () => {
  const { ui } = mount({
    list: async () => ({ rows: [row("healthy")] }),
    whatsappOverview: async () => overview,
  });
  const view = rtl.render(ui(mod.ConnWhatsAppPage));
  await rtl.screen.findByText("Number 1");
  const text = view.container.textContent;
  assert.ok(text.includes("Signal Story"));
  assert.ok(text.includes("250"));
  assert.ok(text.includes("2 min ago"));
  assert.ok(text.includes("Connected"));
});

test("WhatsApp page: Add a number and Open reach the route, Send a test message calls Colony", async () => {
  const calls = [];
  const { ui } = mount({
    list: async () => ({ rows: [row("healthy")] }),
    whatsappOverview: async () => overview,
    sendWhatsappTest: async () => {
      calls.push("test");
    },
  });
  rtl.render(
    ui(mod.ConnWhatsAppPage, {
      onAdd: () => calls.push("add"),
      onOpenNumber: (id) => calls.push(`open:${id}`),
    }),
  );
  await rtl.screen.findByText("Number 1");
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Add a number" }));
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Open" }));
  await rtl.act(async () => {
    rtl.fireEvent.click(
      rtl.screen.getByRole("button", { name: "Send a test message" }),
    );
  });
  assert.deepEqual(calls, ["add", "open:c1", "test"]);
});

test("WhatsApp page: a later check shows up after a refetch", async () => {
  let rows = [row("healthy")];
  const { client, ui } = mount({
    list: async () => ({ rows }),
    whatsappOverview: async () => overview,
  });
  rtl.render(ui(mod.ConnWhatsAppPage));
  await rtl.screen.findByText("Number 1");
  rows = [row("needs_attention", { lastErrorCode: "webhook_silent" })];
  await rtl.act(() =>
    client.invalidateQueries({ queryKey: ["ss", "connections"] }),
  );
  await rtl.screen.findByText(
    "No messages have arrived from the service for a day.",
  );
});

test("WhatsApp page: not connected and unreadable lists say so, and nothing draws before sign-in", async () => {
  const none = mount({
    list: async () => ({ rows: [row("not_connected")] }),
    whatsappOverview: async () => overview,
  });
  const first = rtl.render(none.ui(mod.ConnWhatsAppPage));
  await rtl.screen.findByText(
    "This account is not connected yet. Connect it from Connections.",
  );
  first.unmount();
  const broken = mount({
    list: async () => {
      throw new Error("offline");
    },
  });
  const second = rtl.render(broken.ui(mod.ConnWhatsAppPage));
  await rtl.screen.findByText(
    "This page could not be loaded. Try again in a moment.",
  );
  second.unmount();
  const bare = rtl.render(h(mod.ConnWhatsAppPage));
  assert.equal(bare.container.textContent, "");
  bare.unmount();
  const bareAdd = rtl.render(h(mod.ConnWhatsAppAddPage));
  assert.equal(bareAdd.container.textContent, "");
});

test("Add page: the code request goes to Colony and a sent code returns to the page", async () => {
  const requested = [];
  let sentBack = 0;
  const { ui } = mount({
    list: async () => ({ rows: [] }),
    requestWhatsappCode: async (draft) => {
      requested.push(draft);
    },
  });
  rtl.render(ui(mod.ConnWhatsAppAddPage, { onCodeSent: () => sentBack++ }));
  rtl.fireEvent.change(rtl.screen.getByLabelText("Number"), {
    target: { value: "+27 60 000 0000" },
  });
  rtl.fireEvent.change(rtl.screen.getByLabelText("Name people see"), {
    target: { value: "Signal Story" },
  });
  await rtl.act(async () => {
    rtl.fireEvent.click(
      rtl.screen.getByRole("button", { name: "Send the code" }),
    );
  });
  assert.deepEqual(requested, [
    { number: "+27 60 000 0000", name: "Signal Story", method: "sms" },
  ]);
  assert.equal(sentBack, 1);
});

test("Add page: a refusal from Colony is shown and the dialog stays", async () => {
  let sentBack = 0;
  const { ui } = mount({
    list: async () => ({ rows: [] }),
    requestWhatsappCode: async () => {
      throw new Error("Meta says this number is already in use.");
    },
  });
  rtl.render(ui(mod.ConnWhatsAppAddPage, { onCodeSent: () => sentBack++ }));
  rtl.fireEvent.change(rtl.screen.getByLabelText("Number"), {
    target: { value: "+27 60 000 0000" },
  });
  rtl.fireEvent.change(rtl.screen.getByLabelText("Name people see"), {
    target: { value: "Signal Story" },
  });
  await rtl.act(async () => {
    rtl.fireEvent.click(
      rtl.screen.getByRole("button", { name: "Send the code" }),
    );
  });
  await rtl.screen.findByText("Meta says this number is already in use.");
  assert.equal(sentBack, 0);
});

test("Add page: Send the code with no service wired says so, and does not close or pretend", async () => {
  let sentBack = 0;
  const { ui } = mount({ list: async () => ({ rows: [] }) });
  rtl.render(ui(mod.ConnWhatsAppAddPage, { onCodeSent: () => sentBack++ }));
  rtl.fireEvent.change(rtl.screen.getByLabelText("Number"), {
    target: { value: "+27 60 000 0000" },
  });
  rtl.fireEvent.change(rtl.screen.getByLabelText("Name people see"), {
    target: { value: "Signal Story" },
  });
  await rtl.act(async () => {
    rtl.fireEvent.click(
      rtl.screen.getByRole("button", { name: "Send the code" }),
    );
  });
  await rtl.screen.findByText(
    "Adding a number is not available right now. Restart the app and try again.",
  );
  assert.equal(sentBack, 0);
});

test("Add page: an added number moves to the test step and shows the webhook address to give Meta", async () => {
  const added = {
    connectionId: "5195e000-0000-4000-8000-0000000000aa",
    webhookUrl:
      "https://api.canary.signalstory.co.za/hooks/whatsapp/5195e000-0000-4000-8000-0000000000aa",
  };
  const seen = [];
  const { ui } = mount({
    list: async () => ({ rows: [] }),
    requestWhatsappCode: async () => added,
  });
  rtl.render(ui(mod.ConnWhatsAppAddPage, { onCodeSent: (a) => seen.push(a) }));
  assert.equal(rtl.screen.queryByLabelText("Webhook address"), null);
  rtl.fireEvent.change(rtl.screen.getByLabelText("Number"), {
    target: { value: "+27 60 000 0000" },
  });
  rtl.fireEvent.change(rtl.screen.getByLabelText("Name people see"), {
    target: { value: "Signal Story" },
  });
  await rtl.act(async () => {
    rtl.fireEvent.click(
      rtl.screen.getByRole("button", { name: "Send the code" }),
    );
  });
  const field = await rtl.screen.findByLabelText("Webhook address");
  assert.equal(field.value, added.webhookUrl);
  assert.deepEqual(seen, [added]);
  const current = rtl.screen
    .getAllByRole("listitem")
    .filter((li) => li.getAttribute("aria-current") === "step");
  assert.equal(current.length, 1);
  assert.equal(current[0].textContent.includes("Test message"), true);
});
