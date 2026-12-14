// src/app/routes.ts finds every screen's route by import.meta.glob("../screens/*.route.ts"), which only Vite can run. This test
// loads the REAL routes.ts through a Vite server (the app's own config) after writing two probe route files and two files
// the pattern must not take into src/screens, and removes them again. A wrong pattern (a different suffix, one folder
// too deep, a missing eager) makes it fail; it would otherwise yield an empty list and every other test would stay green.
import assert from "node:assert/strict";
import { existsSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { after, test } from "node:test";
import { createServer } from "vite";

const portal = path.resolve(import.meta.dirname, "../..");
const screens = path.join(portal, "src", "screens");

// Names no real screen has, so a parallel test that lists src/screens never mistakes them for a screen. The two files the
// pattern must not take are not .ts or .tsx, so the registry scan (harness.test.ts) never reads them either.
const PROBES = {
  routeB: path.join(screens, "ZzRouteProbeB.route.ts"),
  routeA: path.join(screens, "ZzRouteProbeA.route.ts"),
  notARoute: path.join(screens, "ZzRouteProbeC.route.js"),
  notAnyRoute: path.join(screens, "ZzRouteProbeD.routes.js"),
};

async function loadRouteFactories(): Promise<
  Array<(root: unknown) => unknown>
> {
  const server = await createServer({
    configFile: path.join(portal, "vite.config.ts"),
    logLevel: "silent",
    server: { middlewareMode: true, hmr: false, watch: null },
    appType: "custom",
  });
  try {
    const mod = await server.ssrLoadModule("/src/app/routes.ts");
    return mod.routeFactories as Array<(root: unknown) => unknown>;
  } finally {
    await server.close();
  }
}

// A run killed mid-test never reaches its finally, so probes can outlive it. Clear them before and after: a stale
// probe must never be mistaken for a real route file by the next run (or a parallel scan of src/screens).
const removeProbes = () => {
  for (const file of Object.values(PROBES)) rmSync(file, { force: true });
};
after(removeProbes);

test("routes.ts takes src/screens/*.route.ts, in file name order, and nothing else", {
  timeout: 60_000,
}, async () => {
  removeProbes();
  try {
    writeFileSync(PROBES.routeB, 'export default () => "B";\n');
    writeFileSync(PROBES.routeA, 'export default () => "A";\n');
    writeFileSync(PROBES.notARoute, 'export default () => "C";\n');
    writeFileSync(PROBES.notAnyRoute, 'export default () => "D";\n');
    const factories = await loadRouteFactories();
    assert.deepEqual(
      factories.map((make) => make(null)),
      ["A", "B"],
    );
  } finally {
    for (const file of Object.values(PROBES)) rmSync(file, { force: true });
  }
  assert.ok(
    !Object.values(PROBES).some((file) => existsSync(file)),
    "the probe files are removed",
  );
});

test("with no route file there are no routes (the app is the guarded frame)", {
  timeout: 60_000,
}, async () => {
  removeProbes();
  assert.deepEqual(await loadRouteFactories(), []);
});
