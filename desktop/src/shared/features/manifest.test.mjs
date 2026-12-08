import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const manifest = JSON.parse(
  readFileSync(
    new URL("../../../../preview-features.json", import.meta.url),
    "utf8",
  ),
);

test("cut experiments are not offered in the preview features manifest", () => {
  const ids = manifest.features.map(({ id }) => id);

  for (const cut of ["projects", "workflows", "pulse", "forum"]) {
    assert.ok(!ids.includes(cut), `${cut} must not be a preview feature`);
  }
});

test("map layout is an opt-in desktop experiment", () => {
  const mapHome = manifest.features.find(({ id }) => id === "map_home");

  assert.equal(mapHome?.name, "Map layout");
  assert.equal(
    mapHome?.description,
    "Experimental: the company map as home, with a top bar. The sidebar is the normal layout.",
  );
  assert.equal(mapHome?.defaultEnabled, false);
  assert.deepEqual(mapHome?.platforms, ["desktop"]);
});
