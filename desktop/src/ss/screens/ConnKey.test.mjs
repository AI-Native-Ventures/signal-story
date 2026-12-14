// P2-T13: the key-only connect page (Outscraper, Logo.dev) in a DOM (jsdom + @testing-library/react). No board draws these
// two pages (ruling R9), so they are not pixel-checked: the first test proves they are the Cloudflare page's layout, by
// component tree, and the rest click and read. Every test fails when the wiring it names is removed.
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
const cloudflare = fixtureOf("ConnCloudflare");
const outscraper = fixtureOf("ConnOutscraper");
const logoDev = fixtureOf("ConnLogoDev");

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let React;
let ui;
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
  ui = await import("@signal-story/ui");
  mod = {
    ...(await import("./ConnKey.tsx")),
    ...(await import("./ConnKey.vm.ts")),
    ...(await import("./ConnCloudflare.tsx")),
  };
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const h = (...args) => React.createElement(...args);
const showKey = (vm, props = {}) =>
  rtl.render(h(mod.ConnKeyScreen, { vm, ...props }));
const showCloudflare = (vm) => rtl.render(h(mod.ConnCloudflareScreen, { vm }));
const keyField = () => rtl.screen.getByLabelText("Key", { selector: "input" });

// ---- the component tree -------------------------------------------------------------------------------------------

/** The name React gives a component: a function's name, or what a memo or forwardRef wraps. */
function nameOf(type) {
  if (typeof type === "function") return type.displayName ?? type.name;
  if (type && typeof type === "object") {
    return (
      type.displayName ??
      (type.type ? nameOf(type.type) : undefined) ??
      (type.render ? nameOf(type.render) : undefined)
    );
  }
  return undefined;
}

/**
 * The tree of library components a render drew, as nested [name, children] pairs, in order. Plain elements, React's own
 * and this repo's local components are left out: what is compared is which `@signal-story/ui` parts are used and how they
 * nest. Text is never read.
 */
function libraryTree(container) {
  const rootKey = Object.keys(container).find((k) =>
    k.startsWith("__reactContainer$"),
  );
  assert.ok(rootKey, "the render has a React root");
  const library = new Set(Object.keys(ui));
  const walk = (fiber) => {
    const nodes = [];
    for (let f = fiber; f; f = f.sibling) {
      const name = nameOf(f.type);
      const inner = walk(f.child);
      if (name && library.has(name)) nodes.push([name, inner]);
      else nodes.push(...inner);
    }
    return nodes;
  };
  // The container keeps the first root fiber; after the first commit the live tree hangs off its alternate.
  const root = container[rootKey];
  return walk((root.child ? root : root.alternate).child);
}

/**
 * The page frame: the UNSQUEEZED library tree (every part, in order, runs of equal siblings kept), with each Card's
 * contents set aside. Card contents are asserted separately and exactly below (`cardParts`): folding them out of this
 * frame comparison is the one deliberate fold, and it is named here rather than hiding inside a skeleton. Everything
 * outside a card (frame, nav, trail, title, badge, figures) must match the Cloudflare page part for part, in order.
 */
function frameOf(tree) {
  return tree.map(([name, children]) =>
    name === "Card" ? [name, []] : [name, frameOf(children)],
  );
}

/** The direct library parts inside each Card of a tree, in order. */
function cardParts(tree) {
  const cards = [];
  const walk = (nodes) => {
    for (const [name, children] of nodes) {
      if (name === "Card") cards.push(children.map(([n]) => n));
      walk(children);
    }
  };
  walk(tree);
  return cards;
}

/**
 * The frame a key page must have, derived from the Cloudflare page's own rendered frame plus the two differences the
 * brief allows: the key pages carry two figures (the Cloudflare page carries four) and three cards (it carries two).
 * The reference counts are asserted, so a change to the Cloudflare page fails here loudly instead of silently
 * re-deriving the expectation.
 */
function expectedKeyFrame(referenceFrame) {
  const shell = referenceFrame.find(([n]) => n === "AdminShell");
  assert.ok(shell, "the reference tree has the shell");
  const children = shell[1];
  const tiles = children.filter(([n]) => n === "StatTile");
  const cards = children.filter(([n]) => n === "Card");
  assert.equal(tiles.length, 4, "the Cloudflare page carries four figures");
  assert.equal(cards.length, 2, "the Cloudflare page carries two cards");
  const kept = children.filter(([n]) => n !== "StatTile");
  const at = kept.findIndex(([n]) => n === "Card");
  kept.splice(at, 0, ...tiles.slice(0, 2));
  kept.push(["Card", []]);
  return referenceFrame.map(([n, c]) => (n === "AdminShell" ? [n, kept] : [n, c]));
}

test("same_tree_as_cloudflare: both key pages are the Cloudflare page's layout, library part for part, in order", () => {
  const referenceTree = libraryTree(showCloudflare(cloudflare).container);
  rtl.cleanup();
  // The reference is a real page: a frame, the trail, a title with its badge, figures and cards.
  const flat = JSON.stringify(frameOf(referenceTree));
  for (const part of [
    "AdminShell",
    "AdminNav",
    "Breadcrumb",
    "PageTitle",
    "StatusBadge",
    "Button",
    "StatTile",
    "Card",
  ]) {
    assert.ok(flat.includes(`"${part}"`), `the reference tree has ${part}`);
  }
  const expected = expectedKeyFrame(frameOf(referenceTree));
  for (const vm of [outscraper, logoDev]) {
    const tree = libraryTree(showKey(vm).container);
    assert.deepEqual(frameOf(tree), expected, vm.kind);
    rtl.cleanup();
  }
  // Additional assertion, separate from the frame: what is inside each card, exactly. Dropping or duplicating a part
  // inside a card fails here.
  const wantCards = {
    outscraper: [["TextField", "Button"], ["HairlineRow"], ["TextField"]],
    logo_dev: [["TextField", "Button"], ["HairlineRow"], ["HairlineRow"]],
  };
  for (const vm of [outscraper, logoDev]) {
    const tree = libraryTree(showKey(vm).container);
    assert.deepEqual(cardParts(tree), wantCards[vm.kind], `${vm.kind} cards`);
    rtl.cleanup();
  }
});

test("same_tree_as_cloudflare: the check can fail on the rendered component (a page whose nav count is gone is not the same tree)", () => {
  const referenceTree = libraryTree(showCloudflare(cloudflare).container);
  rtl.cleanup();
  const expected = expectedKeyFrame(frameOf(referenceTree));
  // The same page, rendered with no tracked count: the Count part leaves the nav, so the trees must differ. This
  // manipulates the component's output through its view model, not an extracted array.
  const withoutCount = { ...outscraper, needsCount: undefined };
  const tree = libraryTree(showKey(withoutCount).container);
  assert.notDeepEqual(
    frameOf(tree),
    expected,
    "a key page with no nav count is not the Cloudflare layout",
  );
  const flat = JSON.stringify(tree);
  assert.ok(!flat.includes('"Count"'), "the rendered page really has no Count part");
});

// ---- the words ----------------------------------------------------------------------------------------------------

test("Outscraper: the board row's words, the key field and the daily cap", () => {
  const { container } = showKey(outscraper);
  const text = container.textContent;
  for (const word of [
    "Outscraper",
    "Connected",
    "Open on Outscraper",
    "Last 4",
    "7f3a",
    "Searching Google Maps",
    "Used by",
    "Scout",
    "Limits",
    "Daily spend cap",
    "Replace key",
  ]) {
    assert.ok(text.includes(word), `shows ${word}`);
  }
  assert.equal(rtl.screen.getByLabelText("Daily spend cap").value, "");
});

test("Logo.dev: its words, and no limit to set", () => {
  const { container } = showKey(logoDev);
  const text = container.textContent;
  for (const word of [
    "Logo.dev",
    "Business logos in lists",
    "Scout",
    "No limit",
    "c91d",
  ]) {
    assert.ok(text.includes(word), `shows ${word}`);
  }
  assert.equal(rtl.screen.queryByLabelText("Daily spend cap"), null);
  assert.ok(!text.includes("Daily spend cap"));
});

test("a page with no key yet is the connect sheet: Not connected, Connect, no last 4", () => {
  const vm = mod.connKeyVmFromRow("logo_dev", undefined, 5);
  assert.equal(vm.status, "not_connected");
  const { container } = showKey(vm);
  assert.ok(container.textContent.includes("Not connected"));
  assert.ok(container.textContent.includes("No key yet"));
  assert.ok(rtl.screen.getByRole("button", { name: "Connect" }));
});

test("Open on ... hands the dashboard address to the parent and does not follow the link", () => {
  const opened = [];
  showKey(outscraper, { onOpenExternal: (url) => opened.push(url) });
  rtl.fireEvent.click(rtl.screen.getByText("Open on Outscraper"));
  assert.deepEqual(opened, ["https://app.outscraper.com"]);
});

// ---- the key field ------------------------------------------------------------------------------------------------

test("key_field_rules: a password field, trimmed on submit, cleared after a save and never filled from the page's data", async () => {
  const sent = [];
  showKey(outscraper, { onConnect: async (input) => void sent.push(input) });
  const field = keyField();
  assert.equal(field.getAttribute("type"), "password");
  // Never filled: not from the saved key's last four, not from anything.
  assert.equal(field.value, "");
  const save = rtl.screen.getByRole("button", { name: "Replace key" });
  assert.equal(save.getAttribute("aria-disabled"), "true");

  rtl.fireEvent.change(field, {
    target: { value: "  sk_test_abcdef123456  \n" },
  });
  rtl.fireEvent.click(save);
  await rtl.waitFor(() => assert.equal(sent.length, 1));
  assert.deepEqual(sent[0], { secret: "sk_test_abcdef123456" });
  // After the save the field is empty again and the key is nowhere on the page.
  await rtl.waitFor(() => assert.equal(keyField().value, ""));
  assert.ok(!document.body.innerHTML.includes("sk_test_abcdef123456"));
});

test("key_field_rules: the page shows the last 4 and nothing more of a saved key", () => {
  const vm = { ...outscraper, last4: "9z9z" };
  const { container } = showKey(vm);
  assert.ok(container.textContent.includes("9z9z"));
  assert.equal(keyField().value, "");
  // The view model has nowhere to hold a key.
  assert.ok(!Object.keys(vm).some((k) => /secret|key$/i.test(k)));
});

test("connKeyVmFromRow: an overlong secretLast4 is cut to the last 4 on the page (defence in depth)", () => {
  const vm = mod.connKeyVmFromRow("outscraper", {
    kind: "outscraper",
    status: "healthy",
    secretLast4: "sk_live_abcdef9876",
  });
  assert.equal(vm.last4, "9876");
  const { container } = showKey(vm);
  assert.ok(container.textContent.includes("9876"));
  assert.ok(!container.textContent.includes("sk_live_abcdef9876"));
  assert.ok(!container.textContent.includes("abcdef"));
});

test("lastCheckedAt is shown in Johannesburg time, not UTC", () => {
  // 22:30 UTC on the 11th is 00:30 on the 12th in Johannesburg.
  const vm = { ...outscraper, lastCheckedAt: "2026-12-11T22:30:00Z" };
  const { container } = showKey(vm);
  assert.ok(container.textContent.includes("12 Dec"), "the Johannesburg day shows");
  assert.ok(container.textContent.includes("00:30"), "the Johannesburg time shows");
  assert.ok(!container.textContent.includes("22:30"), "the UTC time does not show");
});

test("key_field_rules: a failed save keeps what was typed and says why under the field", async () => {
  showKey(logoDev, {
    onConnect: async () => {
      throw new Error("That key was not accepted.");
    },
  });
  rtl.fireEvent.change(keyField(), { target: { value: "bad-key" } });
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Replace key" }));
  await rtl.waitFor(() =>
    assert.ok(
      rtl.screen.getByText("That key was not accepted."),
      "the reason shows",
    ),
  );
  assert.equal(keyField().value, "bad-key");
});

test("a key is sent once: a second press while the first is saving does nothing", async () => {
  let release;
  const sent = [];
  showKey(logoDev, {
    onConnect: (input) => {
      sent.push(input);
      return new Promise((resolve) => {
        release = resolve;
      });
    },
  });
  rtl.fireEvent.change(keyField(), { target: { value: "k1" } });
  const button = rtl.screen.getByRole("button", { name: "Replace key" });
  rtl.fireEvent.click(button);
  rtl.fireEvent.click(button);
  rtl.fireEvent.submit(keyField().closest("form"));
  assert.equal(sent.length, 1);
  release();
  await rtl.waitFor(() => assert.equal(keyField().value, ""));
});

// ---- the daily cap ------------------------------------------------------------------------------------------------

test("the daily cap is sent only when it was touched, and a new key never rewrites it", async () => {
  const sent = [];
  showKey(outscraper, { onConnect: async (input) => void sent.push(input) });
  const cap = rtl.screen.getByLabelText("Daily spend cap");
  rtl.fireEvent.change(keyField(), { target: { value: "k2" } });
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Replace key" }));
  await rtl.waitFor(() => assert.equal(sent.length, 1));
  assert.deepEqual(sent[0], { secret: "k2" });

  rtl.fireEvent.change(cap, { target: { value: "75" } });
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Replace key" }));
  await rtl.waitFor(() => assert.equal(sent.length, 2));
  assert.deepEqual(sent[1], { config: { daily_spend_cap: 75 } });

  rtl.fireEvent.change(cap, { target: { value: "0" } });
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Replace key" }));
  await rtl.waitFor(() => assert.equal(sent.length, 3));
  assert.deepEqual(sent[2], { config: { daily_spend_cap: null } });
});

test("a cap that is not a whole number is refused on the page and nothing is sent", async () => {
  const sent = [];
  showKey(outscraper, { onConnect: async (input) => void sent.push(input) });
  for (const bad of ["12.5", "-3", "ten", "R50", "99999999"]) {
    rtl.fireEvent.change(rtl.screen.getByLabelText("Daily spend cap"), {
      target: { value: bad },
    });
    rtl.fireEvent.click(
      rtl.screen.getByRole("button", { name: "Replace key" }),
    );
    await rtl.waitFor(() =>
      assert.ok(
        rtl.screen.getByText("Use a whole number of rand, 0 or more."),
        bad,
      ),
    );
  }
  assert.equal(sent.length, 0);
});

test("parseSpendCap: whole rand, 0 is no cap", () => {
  assert.equal(mod.parseSpendCap("50"), 50);
  assert.equal(mod.parseSpendCap(" 50 "), 50);
  assert.equal(mod.parseSpendCap("0"), null);
  for (const bad of ["", "1.5", "-1", "1e3", "٣", "10000000", "1000001"]) {
    assert.equal(mod.parseSpendCap(bad), undefined, bad);
  }
});

test("connKeyVmFromRow: last 4, status and the check time come from the relay's row, never a key", () => {
  const vm = mod.connKeyVmFromRow(
    "outscraper",
    {
      kind: "outscraper",
      status: "needs_attention",
      lastErrorCode: "key_rejected",
      secretLast4: "abcd",
      lastCheckedAt: "2026-12-11T10:00:00Z",
      config: { daily_spend_cap: 40 },
    },
    3,
  );
  assert.deepEqual(vm, {
    kind: "outscraper",
    needsCount: 3,
    status: "needs_attention",
    errorCode: "key_rejected",
    last4: "abcd",
    lastCheckedAt: "2026-12-11T10:00:00Z",
    dailySpendCap: 40,
  });
  const logo = mod.connKeyVmFromRow("logo_dev", {
    kind: "logo_dev",
    status: "healthy",
    config: { daily_spend_cap: 40 },
  });
  assert.equal(logo.dailySpendCap, undefined);
  assert.equal(logo.status, "connected");
});

test("a key the relay rejected shows the board's problem line", () => {
  const { container } = showKey({
    ...outscraper,
    status: "needs_attention",
    errorCode: "key_rejected",
  });
  assert.ok(
    container.textContent.includes("The key was turned away. Paste a new one."),
  );
});
