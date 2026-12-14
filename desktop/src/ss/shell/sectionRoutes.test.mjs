// P1-T12 fix2: every section address, rendered through the real router (memory history), the real root layout and the real route
// files, draws something: Home and Settings draw their own page, every held section draws the holding page.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { HELD_SECTIONS } from "./holding.ts";
import { SECTIONS, SECTION_PATHS } from "./sections.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    self: dom.window,
    window: dom.window,
  });
  // Home loads its figures on mount: the relay is not there, so the call fails and Home draws its "could not load" page.
  globalThis.fetch = async () => {
    throw new Error("no relay in this test");
  };
});
afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});
after(() => dom.window.close());

/** Renders `path` through a router made of the real root layout and the real route files for the built sections. */
async function renderAt(path, canary) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const router = await import("@tanstack/react-router");
  const { RootLayout } = await import("../../app/routes/root.tsx");
  const home = (await import("../../app/routes/index.tsx")).Route;
  const settings = (await import("../../app/routes/settings.tsx")).Route;
  const computer = (await import("../../app/routes/settings.computer.tsx"))
    .Route;
  const rootRoute = router.createRootRoute({
    component: () => createElement(RootLayout, { canary }),
  });
  const child = (route, to) =>
    route.update({ id: to, path: to, getParentRoute: () => rootRoute });
  const tree = rootRoute.addChildren([
    home.update({ id: "/", path: "/", getParentRoute: () => rootRoute }),
    child(settings, "/settings"),
    child(computer, "/settings/computer"),
  ]);
  const r = router.createRouter({
    routeTree: tree,
    history: router.createMemoryHistory({ initialEntries: [path] }),
  });
  await r.load();
  const view = rtl.render(createElement(router.RouterProvider, { router: r }));
  await rtl.act(async () => {});
  return { view, rtl, router: r };
}

const heading = (view) => view.container.querySelector("h1")?.textContent;

test("every_section_draws: each of the 15 addresses draws a page through the real router, never nothing", async () => {
  const held = new Set(Object.keys(HELD_SECTIONS));
  for (const section of SECTIONS) {
    const { view } = await renderAt(SECTION_PATHS[section], true);
    assert.ok(
      view.container.textContent.trim().length > 0,
      `${section} drew nothing`,
    );
    if (held.has(section)) {
      assert.ok(
        view.container.textContent.includes("Coming in a later phase"),
        `${section} is held and draws the holding page`,
      );
    } else {
      assert.ok(
        !view.container.textContent.includes("Coming in a later phase") ||
          section === "settings",
        section,
      );
    }
    view.unmount();
  }
});

test("settings_routes: /settings opens My profile and /settings/computer draws its page (the waiting pane without services)", async () => {
  const index = await renderAt("/settings", false);
  assert.equal(heading(index.view), "Settings");
  // /settings opens My profile (T13): the Settings list is on screen with My profile current.
  const current = index.view.container.querySelector(
    "nav[aria-label='Settings'] [aria-current='page']",
  );
  assert.equal(current?.textContent, "My profile");
  assert.ok(
    !index.view.container.textContent.includes("Coming in a later phase"),
  );
  index.view.unmount();

  const computer = await renderAt("/settings/computer", false);
  assert.ok(
    computer.view.container.querySelector(
      "[data-testid='ss-services-waiting']",
    ),
  );
  computer.view.unmount();
});
