// client/Home, HomeFailed and HomePaused behaviour: the three banners, the six rows, the singular copy, the amount from the
// view model, and a taken down site drawn with the paused layout. The pixels and the exact copy are checked by
// `pnpm -C portals/client test:screens` (visual entries client/Home, client/HomeFailed, client/HomePaused).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { type HomeVm, formatRand, homeStateOf } from "./Home.vm.ts";

const fixtureOf = (board: string): HomeVm =>
  JSON.parse(
    readFileSync(
      path.resolve(
        import.meta.dirname,
        `../../../../ui-refs/fixtures/client/${board}.json`,
      ),
      "utf8",
    ),
  );
const live = fixtureOf("Home");
const failed = fixtureOf("HomeFailed");
const paused = fixtureOf("HomePaused");

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    window: dom.window,
    HTMLElement: dom.window.HTMLElement,
    Node: dom.window.Node,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

async function draw(vm: HomeVm) {
  const { createElement } = await import("react");
  const { render, within } = await import("@testing-library/react");
  const { HomeScreen } = await import("./Home.tsx");
  const view = render(createElement(HomeScreen, { vm }));
  const show = (next: HomeVm) =>
    view.rerender(createElement(HomeScreen, { vm: next }));
  return { ...view, show, body: within(document.body) };
}

const rowTexts = (root: HTMLElement) =>
  Array.from(root.querySelectorAll("main a.ss-list-row")).map(
    (a) => a.textContent,
  );

test("live_banner_and_six_rows", async () => {
  const { body, container } = await draw(live);
  assert.ok(body.getByText("Your website is live"));
  assert.ok(body.getByText("kasicoals.co.za"));
  const open = body.getByRole("link", { name: "Open my website" });
  assert.equal(open.getAttribute("href"), "https://kasicoals.co.za");
  assert.ok(body.queryByText("Fix my payment") === null);
  assert.deepEqual(rowTexts(container), [
    "This week's posts3 new posts are ready",
    "My business detailsHours, address, phone, prices",
    "My brandLogo, colours and files",
    "Ask for a changeWording, photos, anything else",
    "Tell a friendEarn 30% of their first month",
    "Talk to us1 new message",
  ]);
  assert.ok(body.getByText("Kasi Coals"));
});

test("failed_banner", async () => {
  const { body } = await draw(failed);
  assert.ok(body.getByText("Your payment didn't go through"));
  assert.ok(
    body.getByText(
      "Your website is still up. We try your card again in 3 days.",
    ),
  );
  const fix = body.getByRole("link", { name: "Fix my payment" });
  assert.equal(fix.getAttribute("href"), "/fix-payment");
  assert.ok(body.queryByText("Open my website") === null);
  assert.equal(
    body.getAllByRole("alert").length,
    1,
    "a failed payment is announced at once",
  );
});

test("failed_banner says day for one day and soon when no retry is booked", async () => {
  const { body, show } = await draw({ ...failed, nextRetryInDays: 1 });
  assert.ok(
    body.getByText(
      "Your website is still up. We try your card again in 1 day.",
    ),
  );
  show({ ...failed, nextRetryInDays: null });
  assert.ok(
    body.getByText("Your website is still up. We try your card again soon."),
  );
});

test("paused_banner takes the amount from the view model", async () => {
  const { body, show } = await draw(paused);
  assert.ok(body.getByText("Your website is paused"));
  assert.ok(
    body.getByText(
      "Visitors can't see it right now. Pay and it is back on in minutes.",
    ),
  );
  const pay = body.getByRole("link", { name: "Pay R500 and switch it on" });
  assert.equal(pay.getAttribute("href"), "/fix-payment");
  show({ ...paused, dueCents: 150000 });
  assert.ok(body.getByRole("link", { name: "Pay R1,500 and switch it on" }));
  assert.ok(body.queryByText("Pay R500 and switch it on") === null);
});

test("singular_copy: 1 new post and 1 new message use the singular keys, many use the plural", async () => {
  const { body, show } = await draw({ ...live, newPosts: 1, newMessages: 1 });
  assert.ok(body.getByText("1 new post is ready"));
  assert.ok(body.getByText("1 new message"));
  show({ ...live, newPosts: 2, newMessages: 5 });
  assert.ok(body.getByText("2 new posts are ready"));
  assert.ok(body.getByText("5 new messages"));
  show({ ...live, newPosts: 0, newMessages: 0 });
  assert.ok(body.getByText("No new posts yet"));
  assert.ok(body.getByText("No new messages"));
});

test("taken_down_uses_the_paused_layout: paused, taken_down and ended all draw HomePaused", async () => {
  for (const server of ["paused", "taken_down", "ended"] as const) {
    assert.equal(homeStateOf(server), "paused", server);
    const { body, unmount } = await draw({
      ...live,
      state: homeStateOf(server),
    });
    assert.ok(body.getByText("Your website is paused"), server);
    assert.ok(
      body.getByRole("link", { name: "Pay R500 and switch it on" }),
      server,
    );
    unmount();
  }
  // A pending cancel is still a live site (plan gap G1): the normal Home.
  assert.equal(homeStateOf("cancel_pending"), "live");
  assert.equal(homeStateOf("live"), "live");
  assert.equal(homeStateOf("failed"), "failed");
});

test("an unknown server state is refused, never drawn as some other banner", () => {
  assert.throws(
    () => homeStateOf("on_fire" as never),
    /unknown site state: on_fire/,
  );
});

test("a new view model changes the banner (nothing is seeded once)", async () => {
  const { body, show } = await draw(live);
  assert.ok(body.getByText("Your website is live"));
  show(paused);
  assert.ok(body.queryByText("Your website is live") === null);
  assert.ok(body.getByText("Your website is paused"));
  show({ ...live, address: "mamazodwa.co.za", business: "Mama Zodwa Hair" });
  assert.ok(body.getByText("mamazodwa.co.za"));
  assert.ok(body.getByText("Mama Zodwa Hair"));
  assert.ok(body.queryByText("Kasi Coals") === null);
});

test("the tab bar has Home, Posts, Photos and My plan, with Home as the page on screen", async () => {
  const { body } = await draw(live);
  const nav = body.getByRole("navigation");
  const links = Array.from(nav.querySelectorAll("a"));
  assert.deepEqual(
    links.map((a) => a.textContent),
    ["Home", "Posts", "Photos", "My plan"],
  );
  assert.deepEqual(
    links.map((a) => a.getAttribute("aria-current")),
    ["page", null, null, null],
  );
});

test("every row is a link to its own page", async () => {
  const { container } = await draw(live);
  const hrefs = Array.from(
    container.querySelectorAll("main a.ss-list-row"),
  ).map((a) => a.getAttribute("href"));
  assert.deepEqual(hrefs, [
    "/posts",
    "/details",
    "/brand",
    "/change",
    "/refer",
    "/chat",
  ]);
});

test("formatRand writes whole rand as the boards do, from whole cents only", () => {
  assert.equal(formatRand(50000), "R500");
  assert.equal(formatRand(150000), "R1,500");
  assert.equal(formatRand(36667), "R366.67");
  assert.equal(formatRand(0), "R0");
  assert.equal(formatRand(-10000), "-R100");
  assert.equal(formatRand(-36667), "-R366.67");
  assert.throws(() => formatRand(500.5), /whole number of cents/);
});
