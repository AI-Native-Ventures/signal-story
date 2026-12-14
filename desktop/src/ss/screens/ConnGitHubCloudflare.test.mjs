// P1-T16: the GitHub and Cloudflare connection pages in a DOM (jsdom + @testing-library/react). The boards themselves are
// checked pixel for pixel by `pnpm -C desktop test:screens --grep "ConnGitHub|ConnCloudflare"`; these tests click, and read
// the words. Every test fails when the wiring it names is removed. The relay API is a plain fake: no network.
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
const github = fixtureOf("ConnGitHub");
const cloudflare = fixtureOf("ConnCloudflare");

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
    ...(await import("./ConnGitHub.tsx")),
    ...(await import("./ConnGitHub.vm.ts")),
    ...(await import("./ConnCloudflare.tsx")),
    ...(await import("./ConnCloudflare.vm.ts")),
    ...(await import("../connections/ConnPages.tsx")),
    ...(await import("../connections/ConnectionsServices.tsx")),
  };
});

const clients = [];
afterEach(() => {
  rtl.cleanup();
  // A query client keeps a garbage-collection timer per query; clearing them lets the test process end.
  for (const client of clients.splice(0)) client.clear();
});
after(() => dom.window.close());

const h = (...args) => React.createElement(...args);
const showGithub = (vm, props = {}) =>
  rtl.render(h(mod.ConnGitHubScreen, { vm, ...props }));
const showCloudflare = (vm, props = {}) =>
  rtl.render(h(mod.ConnCloudflareScreen, { vm, ...props }));
const isDisabled = (el) =>
  el.hasAttribute("disabled") || el.getAttribute("aria-disabled") === "true";

// ---- GitHub ------------------------------------------------------------------------------------------------------

test("GitHub: the board's words, the figures and the rows", () => {
  const { container } = showGithub(github);
  const text = container.textContent;
  for (const word of [
    "GitHub",
    "Connected",
    "Organisation",
    "signalstory-sites",
    "Websites kept here",
    "42 live, 3 previews",
    "Changes this week",
    "Rolled back",
    "Latest changes",
    "corner-bakery",
    "New cake prices",
    "1 to 5 of 61",
    "What agents may do",
    "Delete a website store",
    "Never. Only you, on GitHub.",
  ]) {
    assert.ok(text.includes(word), word);
  }
  assert.equal(
    rtl.screen.getAllByRole("button", { name: "History" }).length,
    5,
  );
});

test("GitHub: Open on GitHub goes to the organisation, and the parent opens it", () => {
  const opened = [];
  showGithub(github, { onOpenExternal: (url) => opened.push(url) });
  const link = rtl.screen.getByRole("link", { name: "Open on GitHub" });
  assert.equal(
    link.getAttribute("href"),
    "https://github.com/signalstory-sites",
  );
  rtl.fireEvent.click(link);
  assert.deepEqual(opened, ["https://github.com/signalstory-sites"]);
});

test("GitHub: an organisation name cannot change the address", () => {
  assert.equal(
    mod.githubOrgUrl("a/b?c=d#e"),
    "https://github.com/a%2Fb%3Fc%3Dd%23e",
  );
});

test("GitHub: a row's History button reports the change", () => {
  const seen = [];
  showGithub(github, { onHistory: (id) => seen.push(id) });
  rtl.fireEvent.click(
    rtl.screen.getAllByRole("button", { name: "History" })[2],
  );
  assert.deepEqual(seen, ["c3"]);
});

test("GitHub: Previous is off on the first page and Next asks for the next one", () => {
  let next = 0;
  let previous = 0;
  showGithub(github, {
    onNext: () => {
      next += 1;
    },
    onPrevious: () => {
      previous += 1;
    },
  });
  const prev = rtl.screen.getByRole("button", { name: "Previous" });
  assert.ok(isDisabled(prev));
  rtl.fireEvent.click(prev);
  assert.equal(previous, 0);
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Next" }));
  assert.equal(next, 1);
});

test("GitHub: a rule that is never allowed is marked, and the others are ticked", () => {
  showGithub(github);
  assert.equal(
    rtl.screen.getAllByRole("img", { name: "Never allowed" }).length,
    1,
  );
  assert.ok(rtl.screen.getAllByRole("img", { name: "Done" }).length >= 4);
});

test("GitHub: an account that needs a person says why, in words, for each code", () => {
  const cases = [
    ["token_rejected", "The token was turned away. Paste a new one."],
    [
      "cannot_create_repos",
      "The token cannot make new stores. Check its permissions.",
    ],
    ["org_not_found", "The organisation was not found."],
    ["unreachable", "Could not reach the service. It will be tried again."],
    ["something_new", "The last check did not pass."],
  ];
  for (const [code, words] of cases) {
    const { container, unmount } = showGithub({
      status: "needs_attention",
      errorCode: code,
      org: "signalstory-sites",
    });
    assert.ok(container.textContent.includes("Needs attention"), code);
    assert.ok(container.textContent.includes(words), code);
    unmount();
  }
  const ok = showGithub({ status: "connected", org: "signalstory-sites" });
  assert.ok(!ok.container.textContent.includes("turned away"));
});

test("GitHub: with only the relay's row there is no table, and the test store is named", () => {
  const vm = mod.connGitHubVmFromRow({
    kind: "github",
    status: "healthy",
    lastErrorCode: null,
    detail: {
      org: "signalstory-sites",
      testRepo: "ss-connection-check-20261210-1432",
    },
  });
  assert.deepEqual(vm, {
    status: "connected",
    org: "signalstory-sites",
    testRepo: "ss-connection-check-20261210-1432",
  });
  const { container } = showGithub(vm);
  assert.ok(
    container.textContent.includes(
      "Test store: ss-connection-check-20261210-1432",
    ),
  );
  assert.equal(rtl.screen.queryByRole("table"), null);
  assert.equal(rtl.screen.queryByRole("button", { name: "History" }), null);
});

test("GitHub: the relay's statuses become the page's badge", () => {
  const status = (s) =>
    mod.connGitHubVmFromRow({ kind: "github", status: s, detail: null }).status;
  assert.equal(status("healthy"), "connected");
  assert.equal(status("checking"), "checking");
  assert.equal(status("needs_attention"), "needs_attention");
});

// ---- Cloudflare --------------------------------------------------------------------------------------------------

test("Cloudflare: the board's words, the figures and the rows", () => {
  const { container } = showCloudflare(cloudflare);
  const text = container.textContent;
  for (const word of [
    "Cloudflare",
    "Connected",
    "Websites hosted",
    "42 live, 3 previews",
    "Website addresses",
    "Waiting for the owner",
    "Certificates expiring",
    "kasicoals.co.za",
    "Pointing, about 1 hour left",
    "Owner must change name servers",
    "Waiting for their login",
    "Being issued",
    "1 to 5 of 39",
    "Put a preview or website live",
    "Remove an address",
    "Asks you first",
    "The registrar does this, with your OK",
  ]) {
    assert.ok(text.includes(word), word);
  }
  assert.equal(
    rtl.screen.getAllByRole("img", { name: "Never allowed" }).length,
    2,
  );
});

test("Cloudflare: more than one hour left is said in hours", () => {
  const vm = structuredClone(cloudflare);
  vm.addresses.rows[1].hoursLeft = 3;
  const { container } = showCloudflare(vm);
  assert.ok(container.textContent.includes("Pointing, about 3 hours left"));
});

test("Cloudflare: each row's button reports its action and address", () => {
  const seen = [];
  showCloudflare(cloudflare, { onAddress: (a, id) => seen.push([a, id]) });
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Help him" }));
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Nudge" }));
  rtl.fireEvent.click(rtl.screen.getAllByRole("button", { name: "Open" })[0]);
  assert.deepEqual(seen, [
    ["help", "a3"],
    ["nudge", "a4"],
    ["open", "a1"],
  ]);
});

test("Cloudflare: Open on Cloudflare goes to the dashboard, and the parent opens it", () => {
  const opened = [];
  showCloudflare(cloudflare, { onOpenExternal: (url) => opened.push(url) });
  const link = rtl.screen.getByRole("link", { name: "Open on Cloudflare" });
  assert.equal(link.getAttribute("href"), "https://dash.cloudflare.com");
  rtl.fireEvent.click(link);
  assert.deepEqual(opened, ["https://dash.cloudflare.com"]);
});

test("Cloudflare: paging asks the parent, and the first page cannot go back", () => {
  let next = 0;
  showCloudflare(cloudflare, {
    onNext: () => {
      next += 1;
    },
  });
  assert.ok(isDisabled(rtl.screen.getByRole("button", { name: "Previous" })));
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Next" }));
  assert.equal(next, 1);
});

test("Cloudflare: an inactive token or a missing zone says so", () => {
  for (const [code, words] of [
    ["token_inactive", "The token is switched off. Paste a new one."],
    ["zone_not_found", "The address list was not found for this token."],
  ]) {
    const { container, unmount } = showCloudflare({
      status: "needs_attention",
      errorCode: code,
    });
    assert.ok(container.textContent.includes(words), code);
    unmount();
  }
});

test("Cloudflare: with only the relay's row the zone is the one figure and there is no table", () => {
  const vm = mod.connCloudflareVmFromRow({
    kind: "cloudflare",
    status: "healthy",
    detail: { zone: "signalstory.co.za" },
  });
  assert.deepEqual(vm, { status: "connected", zone: "signalstory.co.za" });
  const { container } = showCloudflare(vm);
  assert.ok(container.textContent.includes("signalstory.co.za"));
  assert.equal(rtl.screen.queryByRole("table"), null);
});

// ---- The pages the routes mount ----------------------------------------------------------------------------------

function mount(api, openExternal) {
  const client = new Query.QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  clients.push(client);
  const ui = (Page) =>
    h(
      Query.QueryClientProvider,
      { client },
      h(
        mod.ConnectionsServicesProvider,
        { value: { api, openExternal } },
        h(Page),
      ),
    );
  return { client, ui };
}

const row = (kind, status, extra = {}) => ({
  kind,
  status,
  lastErrorCode: null,
  detail: null,
  ...extra,
});

test("GitHub page: draws the relay's row, and a later check shows up after a refetch", async () => {
  let rows = [
    row("github", "healthy", { detail: { org: "signalstory-sites" } }),
  ];
  const { client, ui } = mount({ list: async () => ({ rows }) });
  const view = rtl.render(ui(mod.ConnGitHubPage));
  await rtl.screen.findByText("signalstory-sites");
  assert.ok(view.container.textContent.includes("Connected"));
  rows = [
    row("github", "needs_attention", {
      lastErrorCode: "token_rejected",
      detail: { org: "signalstory-sites" },
    }),
  ];
  await rtl.act(() =>
    client.invalidateQueries({ queryKey: ["ss", "connections"] }),
  );
  await rtl.screen.findByText("The token was turned away. Paste a new one.");
});

test("GitHub page: Open on GitHub uses the app's opener", async () => {
  const opened = [];
  const { ui } = mount(
    {
      list: async () => ({
        rows: [row("github", "healthy", { detail: { org: "o" } })],
      }),
    },
    (url) => opened.push(url),
  );
  rtl.render(ui(mod.ConnGitHubPage));
  const link = await rtl.screen.findByRole("link", { name: "Open on GitHub" });
  rtl.fireEvent.click(link);
  assert.deepEqual(opened, ["https://github.com/o"]);
});

test("Cloudflare page: draws the row for its own kind, not another's", async () => {
  const { ui } = mount({
    list: async () => ({
      rows: [
        row("github", "needs_attention", { lastErrorCode: "token_rejected" }),
        row("cloudflare", "healthy", { detail: { zone: "signalstory.co.za" } }),
      ],
    }),
  });
  const view = rtl.render(ui(mod.ConnCloudflarePage));
  await rtl.screen.findByText("signalstory.co.za");
  assert.ok(!view.container.textContent.includes("turned away"));
});

test("The pages say so when the account is not connected or the list cannot be read", async () => {
  const none = mount({
    list: async () => ({ rows: [row("github", "not_connected")] }),
  });
  const first = rtl.render(none.ui(mod.ConnGitHubPage));
  await rtl.screen.findByText(
    "This account is not connected yet. Connect it from Connections.",
  );
  first.unmount();
  const broken = mount({
    list: async () => {
      throw new Error("offline");
    },
  });
  rtl.render(broken.ui(mod.ConnCloudflarePage));
  await rtl.screen.findByText(
    "This page could not be loaded. Try again in a moment.",
  );
});

test("The pages draw nothing before sign-in has made the services", () => {
  const { container } = rtl.render(h(mod.ConnGitHubPage));
  assert.equal(container.textContent, "");
});
