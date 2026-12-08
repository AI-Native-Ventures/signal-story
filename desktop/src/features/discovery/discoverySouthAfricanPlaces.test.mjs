import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { southAfricanPlaces } from "./discoverySouthAfricanPlaces.ts";

const assetUrl = new URL("./data/south-african-places.json", import.meta.url);
const asset = JSON.parse(readFileSync(assetUrl, "utf8"));

test("the GeoNames bundle stays compact and carries a province for each place", () => {
  assert.ok(readFileSync(assetUrl).byteLength < 400_000);
  assert.equal(asset.places.length, southAfricanPlaces.length);
  assert.ok(southAfricanPlaces.length > 10_000);

  for (const place of southAfricanPlaces) {
    assert.equal(place.countryCode, "ZA");
    assert.ok(place.region);
    assert.ok(Number.isFinite(place.latitude));
    assert.ok(Number.isFinite(place.longitude));
    assert.equal(place.latitude, Number(place.latitude.toFixed(3)));
    assert.equal(place.longitude, Number(place.longitude.toFixed(3)));
  }
});

test("GeoNames includes real Gauteng places for the owner campaign", () => {
  const gauteng = southAfricanPlaces.filter(
    (place) => place.region === "Gauteng",
  );

  assert.ok(gauteng.some((place) => place.label.startsWith("Roodepoort,")));
  assert.ok(gauteng.some((place) => place.label.startsWith("Benoni,")));
  assert.ok(
    gauteng.every((place) => place.label.endsWith("Gauteng, South Africa")),
  );
});
