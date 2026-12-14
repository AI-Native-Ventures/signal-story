// P1-T13: the Settings addresses through the real router, the real root layout and the real route files: a Settings item that is
// not built opens its holding page on a canary build and goes to Settings on any other; the built ones keep their own pages.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";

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
  globalThis.fetch = async () => {
    throw new Error("no relay in this test");
  };
});
afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});
after(() => dom.window.close());

async function renderAt(path, canary) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const router = await import("@tanstack/react-router");
  const { RootLayout } = await import("../../app/routes/root.tsx");
  const routes = {
    "/": (await import("../../app/routes/index.tsx")).Route,
    "/settings": (await import("../../app/routes/settings.tsx")).Route,
    "/settings/people": (await import("../../app/routes/settings.people.tsx"))
      .Route,
    "/settings/roles": (await import("../../app/routes/settings.roles.tsx"))
      .Route,
    "/settings/profile": (await import("../../app/routes/settings.profile.tsx"))
      .Route,
    "/settings/activity": (
      await import("../../app/routes/settings.activity.tsx")
    ).Route,
    "/settings/$section": (
      await import("../../app/routes/settings.$section.tsx")
    ).Route,
  };
  const rootRoute = router.createRootRoute({
    component: () => createElement(RootLayout, { canary }),
  });
  const tree = rootRoute.addChildren(
    Object.entries(routes).map(([to, route]) =>
      route.update({ id: to, path: to, getParentRoute: () => rootRoute }),
    ),
  );
  const r = router.createRouter({
    routeTree: tree,
    history: router.createMemoryHistory({ initialEntries: [path] }),
  });
  await r.load();
  const view = rtl.render(createElement(router.RouterProvider, { router: r }));
  await rtl.act(async () => {});
  await rtl.act(async () => {});
  return { view, router: r };
}

const current = (view) =>
  view.container.querySelector(
    "nav[aria-label='Settings'] [aria-current='page']",
  )?.textContent;

test("settings_held_item_on_canary_opens_its_holding_page", async () => {
  const { view } = await renderAt("/settings/plans", true);
  assert.equal(current(view), "Plans and prices");
  assert.ok(view.container.textContent.includes("Coming in a later phase"));
});

test("settings_held_item_off_canary_goes_to_settings", async () => {
  const { view, router } = await renderAt("/settings/plans", false);
  assert.equal(router.state.location.pathname, "/settings");
  assert.ok(!view.container.textContent.includes("Coming in a later phase"));
});

test("settings_an_unknown_address_goes_to_settings_even_on_canary", async () => {
  const { router } = await renderAt("/settings/nothing-here", true);
  assert.equal(router.state.location.pathname, "/settings");
});

test("settings_built_pages_have_their_own_routes_and_current_item", async () => {
  for (const [path, item] of [
    ["/settings/people", "People and access"],
    ["/settings/roles", "People and access"],
    ["/settings/profile", "My profile"],
    ["/settings/activity", "Activity log"],
    ["/settings", "My profile"],
  ]) {
    const { view } = await renderAt(path, true);
    assert.equal(current(view), item, path);
    assert.ok(
      !view.container.textContent.includes("Coming in a later phase"),
      path,
    );
    view.unmount();
  }
});
