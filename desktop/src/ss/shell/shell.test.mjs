// P1-T12: the admin shell. The nav's 15 labels in order under their 4 headings, which address belongs to which section,
// what a canary and a release build do with a section that is not built, and what SsShell gives the pages below it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { HELD_SECTIONS } from "./holding.ts";
import { chooseRoute, disabledSections, pathFor } from "./routing.ts";
import { SECTIONS, SECTION_PATHS, sectionOf } from "./sections.ts";
import { isCanary } from "./channel.ts";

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

const LABELS = [
  "Home",
  "Channels",
  "Pipeline",
  "Needs a person",
  "Lead discovery",
  "Outreach",
  "Previews",
  "Clients",
  "Requests",
  "Setup",
  "Posts",
  "Revenue",
  "Entrepreneurs",
  "Agents",
  "Settings",
];

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const ui = await import("@signal-story/ui");
  const { SsShell } = await import("./SsShell.tsx");
  const { Holding } = await import("../screens/Holding.tsx");
  const { ComputerServicesProvider, useComputerServices } = await import(
    "../computer/ComputerServices.tsx"
  );
  return {
    createElement,
    ...rtl,
    ...ui,
    SsShell,
    Holding,
    ComputerServicesProvider,
    useComputerServices,
  };
}

test("nav_labels: the nav has exactly the 15 labels in order, under the three headings", async () => {
  const t = await tools();
  const view = t.render(t.createElement(t.AdminNav, { active: "home" }));
  const links = [...view.container.querySelectorAll("a")].map((a) =>
    a.textContent.trim(),
  );
  assert.deepEqual(links, LABELS);
  // The headings are written in sentence case; the page's CSS uppercases them.
  const text = view.container.textContent;
  for (const heading of ["Getting clients", "Keeping clients", "Running it"])
    assert.ok(text.includes(heading), heading);
  assert.equal(SECTIONS.length, 15);
});

test("sections: every address belongs to the section it names, and nothing else belongs to one", () => {
  for (const section of SECTIONS)
    assert.equal(sectionOf(SECTION_PATHS[section]), section, section);
  assert.equal(sectionOf("/pipeline/anything"), "pipeline");
  assert.equal(sectionOf("/pipelines"), null);
  assert.equal(sectionOf("/signin"), null);
  assert.equal(sectionOf("/"), "home");
  assert.equal(sectionOf("/discovery"), "leads");
});

test("holding_registry: every section but Home and Settings is held, and each held section is a real section", () => {
  const held = Object.keys(HELD_SECTIONS).sort();
  assert.deepEqual(
    held,
    SECTIONS.filter((s) => s !== "home" && s !== "settings").sort(),
  );
  for (const section of held) assert.ok(SECTIONS.includes(section), section);
});

test("canary_holding: a canary build routes /pipeline to the holding page", () => {
  assert.deepEqual(chooseRoute("/pipeline", true), {
    kind: "holding",
    section: "pipeline",
  });
  assert.deepEqual(chooseRoute("/pipeline/lead-1", true), {
    kind: "holding",
    section: "pipeline",
  });
  assert.deepEqual(chooseRoute("/discovery", true), {
    kind: "holding",
    section: "leads",
  });
  assert.deepEqual(disabledSections(true), []);
});

test("release_redirect: any other build sends a held section's address Home and switches its nav item off", () => {
  assert.deepEqual(chooseRoute("/pipeline", false), {
    kind: "redirect",
    to: "/",
  });
  const off = disabledSections(false);
  assert.ok(off.includes("pipeline") && off.includes("needs"));
  assert.ok(!off.includes("home") && !off.includes("settings"));
});

test("built_sections: Home, Settings and addresses outside the 15 are never held", () => {
  for (const canary of [true, false]) {
    assert.deepEqual(chooseRoute("/", canary), { kind: "page" });
    assert.deepEqual(chooseRoute("/settings", canary), { kind: "page" });
    assert.deepEqual(chooseRoute("/settings/computer", canary), {
      kind: "page",
    });
    assert.deepEqual(chooseRoute("/first-run", canary), { kind: "page" });
  }
});

test("channel: only the value canary is a canary build", () => {
  assert.equal(isCanary("canary"), true);
  assert.equal(isCanary("stable"), false);
  assert.equal(isCanary(undefined), false);
  assert.equal(isCanary(""), false);
});

test("nav_active: the item for the page on screen is the current one, from the holding page too", async () => {
  const t = await tools();
  const view = t.render(t.createElement(t.Holding, { section: "pipeline" }));
  const current = [...view.container.querySelectorAll("[aria-current='page']")];
  assert.deepEqual(
    current.map((a) => a.textContent.trim()),
    ["Pipeline"],
  );
  assert.ok(view.container.textContent.includes("Coming in a later phase"));
});

test("shell_routing: the shell gives the nav its addresses and its switched-off items, and a click opens the address", async () => {
  const t = await tools();
  const opened = [];
  const view = t.render(
    t.createElement(
      t.SsShell,
      { canary: false, onNavigate: (path) => opened.push(path) },
      t.createElement(t.AdminNav, { active: "home" }),
    ),
  );
  const link = (name) =>
    [...view.container.querySelectorAll("a")].find(
      (a) => a.textContent.trim() === name,
    );
  assert.equal(link("Settings").getAttribute("href"), "#/settings");
  assert.equal(link("Lead discovery").getAttribute("aria-disabled"), "true");
  assert.equal(link("Lead discovery").getAttribute("href"), null);
  t.fireEvent.click(link("Settings"));
  assert.deepEqual(opened, ["/settings"]);
  t.fireEvent.click(link("Lead discovery"));
  assert.deepEqual(opened, ["/settings"]);
});

test("shell_canary: on a canary build the held items are links to their holding pages", async () => {
  const t = await tools();
  const opened = [];
  const view = t.render(
    t.createElement(
      t.SsShell,
      { canary: true, onNavigate: (path) => opened.push(path) },
      t.createElement(t.AdminNav, { active: "home" }),
    ),
  );
  const link = [...view.container.querySelectorAll("a")].find(
    (a) => a.textContent.trim() === "Pipeline",
  );
  assert.equal(link.getAttribute("href"), `#${pathFor("pipeline")}`);
  t.fireEvent.click(link);
  assert.deepEqual(opened, ["/pipeline"]);
});

test("shell_services: the pages below the shell read the computer services it was given, and none without", async () => {
  const t = await tools();
  function Reader() {
    const services = t.useComputerServices();
    return t.createElement("p", null, services ? services.signedInAs : "none");
  }
  const none = t.render(
    t.createElement(
      t.SsShell,
      { canary: false, onNavigate: () => {} },
      t.createElement(Reader),
    ),
  );
  assert.equal(none.container.textContent, "none");
  none.unmount();
  const some = t.render(
    t.createElement(
      t.SsShell,
      {
        canary: false,
        onNavigate: () => {},
        services: { api: {}, host: {}, signedInAs: "Ada M." },
      },
      t.createElement(Reader),
    ),
  );
  assert.equal(some.container.textContent, "Ada M.");
});

// ---- fix round 1: every address draws something, one address map, no silent bounce ----

const routesText = readFileSync(
  fileURLToPath(new URL("../../app/routes.ts", import.meta.url)),
  "utf8",
);
const routePaths = new Set(
  [...routesText.matchAll(/route\("([^"]+)"/g)].map((m) => m[1]),
);

test("every_section_draws: a section the registry does not hold has a route and draws something; a held one draws the holding page", async () => {
  const t = await tools();
  const { SettingsIndex } = await import("./SettingsIndex.tsx");
  const held = new Set(Object.keys(HELD_SECTIONS));
  for (const section of SECTIONS) {
    const path = SECTION_PATHS[section];
    if (held.has(section)) {
      // On a canary build the address is the holding page for that section, which draws its name and the later-phase words.
      assert.deepEqual(chooseRoute(path, true), { kind: "holding", section });
      const view = t.render(t.createElement(t.Holding, { section }));
      assert.ok(
        view.container.textContent.includes("Coming in a later phase"),
        section,
      );
      assert.ok(
        view.container.querySelector("h1").textContent.length > 0,
        section,
      );
      view.unmount();
    } else {
      // Not held: a route file serves the address (Home is the index route), and it is never a blank page.
      assert.ok(
        path === "/" || routePaths.has(path),
        `no route for ${section}`,
      );
      assert.deepEqual(chooseRoute(path, true), { kind: "page" });
      assert.deepEqual(chooseRoute(path, false), { kind: "page" });
    }
  }
  // Settings is not held, and until P1-T13 builds it its address draws the holding page, not nothing.
  const settings = t.render(
    t.createElement(SettingsIndex, { pathname: "/settings", outlet: null }),
  );
  assert.ok(settings.container.textContent.includes("Coming in a later phase"));
  assert.equal(settings.container.querySelector("h1").textContent, "Settings");
  settings.unmount();
  // A page below Settings draws through the outlet.
  const below = t.render(
    t.createElement(SettingsIndex, {
      pathname: "/settings/computer",
      outlet: t.createElement("p", null, "this computer"),
    }),
  );
  assert.equal(below.container.textContent, "this computer");
});

test("home_links_resolve: every link target on Home is an address of a real section, and its href is the router's", async () => {
  const { HOME_TARGET_PATHS, homePath } = await import(
    "../shared/homeTargets.ts"
  );
  for (const [target, path] of Object.entries(HOME_TARGET_PATHS)) {
    assert.notEqual(sectionOf(path), null, target);
    assert.equal(
      sectionOf(homePath(target, "item-1")),
      sectionOf(path),
      target,
    );
  }
  assert.equal(homePath("need", "need-1"), "/needs/need-1");
  assert.equal(homePath("find"), "/discovery");
  assert.equal(homePath("prices"), "/settings");
});

test("home_unavailable: on a release build the links to held sections are switched off, and on a canary build they are open", async () => {
  const { unavailableTargets } = await import("./HomeRoute.tsx");
  const release = unavailableTargets(false);
  for (const target of [
    "needs",
    "need",
    "agents",
    "entrepreneurs",
    "clients",
    "find",
    "addEntrepreneur",
    "noAddOn",
  ])
    assert.ok(release.has(target), target);
  // Settings is built in Phase 1: the "Change a price or template" link stays open.
  assert.ok(!release.has("prices"));
  assert.equal(unavailableTargets(true).size, 0);
});

test("services_waiting: a computer page without services says so in words", async () => {
  const t = await tools();
  const { ServicesWaiting } = await import("./ServicesWaiting.tsx");
  const view = t.render(t.createElement(ServicesWaiting));
  assert.ok(
    view.container.textContent.includes("This computer is still being set up"),
  );
});
