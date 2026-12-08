import assert from "node:assert/strict";
import test from "node:test";

import {
  areasSearched,
  inSearchArea,
  nearbyAreas,
  nearbyAreasLeft,
  nextNearbyArea,
  shortAreaName,
} from "./discoveryCampaignAreas.ts";
import { distanceKm } from "./discoveryLocation.ts";
import { provinceAreasOf } from "./discoveryProvinceAreas.ts";
import { suburbsOf } from "./discoveryCityAreas.ts";
import { continuationFor } from "./discoveryCampaignContinuation.ts";

function nearby(label, latitude, longitude) {
  return {
    label,
    latitude,
    longitude,
    countryCode: "NZ",
    region: "Bay of Plenty",
    kind: "suburb",
    boundingBox: null,
  };
}

const RICHARDS_BAY = {
  label: "Richards Bay, Bay of Plenty, New Zealand",
  latitude: -37.7807,
  longitude: 174.0383,
  countryCode: "NZ",
  region: "Bay of Plenty",
  kind: "city",
  boundingBox: null,
  nearby: [
    nearby("Mtunzini, Bay of Plenty, New Zealand", -37.95, 173.75),
    nearby("Meerensee, Bay of Plenty, New Zealand", -37.77, 174.083),
    nearby("Empangeni, Bay of Plenty, New Zealand", -37.762, 173.893),
  ],
};

const SANDTON = {
  label: "Sandton, Gauteng, South Africa",
  latitude: -26.1046,
  longitude: 28.0545,
  countryCode: "ZA",
  region: "Gauteng",
  kind: "suburb",
  boundingBox: null,
};

const JOHANNESBURG = {
  label: "Johannesburg, Gauteng, South Africa",
  latitude: -26.2041,
  longitude: 28.0473,
  countryCode: "ZA",
  region: "Gauteng",
  kind: "city",
  boundingBox: null,
};

const GAUTENG = {
  label: "Gauteng, South Africa",
  latitude: -26.27,
  longitude: 28.12,
  countryCode: "ZA",
  region: "Gauteng",
  kind: "region",
  boundingBox: null,
};

function campaign(areaIndex, pageLog = []) {
  return {
    location: RICHARDS_BAY.label,
    locationSelection: RICHARDS_BAY,
    areaIndex,
    pageLog,
  };
}

function southAfricanCampaign(locationSelection, areaIndex = 0, pageLog = []) {
  return {
    location: locationSelection.label,
    locationSelection,
    areaIndex,
    pageLog,
  };
}

test("non-South-African nearby areas keep the geocoder list, nearest first", () => {
  assert.deepEqual(
    nearbyAreas(campaign(0)).map((place) => shortAreaName(place.label)),
    ["Meerensee", "Empangeni", "Mtunzini"],
  );
});

test("a campaign searches its chosen place until it moves to a nearby area", () => {
  const chosen = campaign(0);
  assert.equal(inSearchArea(chosen), chosen);
  assert.deepEqual(areasSearched(chosen), [RICHARDS_BAY.label]);
  assert.equal(
    nextNearbyArea(chosen)?.label,
    "Meerensee, Bay of Plenty, New Zealand",
  );

  const second = inSearchArea(campaign(2));
  assert.equal(second.location, "Empangeni, Bay of Plenty, New Zealand");
  assert.equal(second.locationSelection.latitude, -37.762);
  assert.equal(
    second.locationSelection.nearby,
    undefined,
    "a nearby area does not carry a list of its own",
  );
  assert.deepEqual(
    areasSearched(
      campaign(2, [
        { page: 1 },
        { page: 2, area: RICHARDS_BAY.label },
        { page: 3, area: "Meerensee, Bay of Plenty, New Zealand" },
        { page: 4, area: "Meerensee, Bay of Plenty, New Zealand" },
      ]),
    ),
    [RICHARDS_BAY.label, "Meerensee, Bay of Plenty, New Zealand"],
    "Empangeni was reached but no page was fetched there yet",
  );
  assert.deepEqual(nearbyAreasLeft(campaign(2)), [
    "Mtunzini, Bay of Plenty, New Zealand",
  ]);
});

test("the non-South-African list ends after its last saved nearby area", () => {
  assert.equal(nextNearbyArea(campaign(3)), null);
  assert.deepEqual(nearbyAreasLeft(campaign(3)), []);
  assert.equal(
    inSearchArea(campaign(9)).location,
    "Mtunzini, Bay of Plenty, New Zealand",
  );
});

test("a searched non-South-African nearby area is not offered again", () => {
  const searched = campaign(0, [
    { page: 1, area: "Meerensee, Bay of Plenty, New Zealand" },
  ]);

  assert.equal(
    nextNearbyArea(searched)?.label,
    "Empangeni, Bay of Plenty, New Zealand",
  );
  assert.deepEqual(nearbyAreasLeft(searched), [
    "Empangeni, Bay of Plenty, New Zealand",
    "Mtunzini, Bay of Plenty, New Zealand",
  ]);
});

test("South African suburb, city, and province searches use real nearby places", () => {
  for (const selected of [SANDTON, JOHANNESBURG, GAUTENG]) {
    const available = nearbyAreas(southAfricanCampaign(selected));
    const preview = nearbyAreasLeft(southAfricanCampaign(selected));

    assert.ok(available.length > 100, selected.label);
    assert.equal(preview.length, 6, selected.label);
    assert.ok(preview.every((label) => label.endsWith("South Africa")));

    const distances = available
      .slice(0, 100)
      .map((place) => distanceKm(selected, place));
    for (let index = 1; index < distances.length; index += 1) {
      assert.ok(distances[index - 1] <= distances[index], selected.label);
    }

    const placeKeys = available
      .slice(0, 100)
      .map(
        (place) =>
          `${shortAreaName(place.label).toLowerCase()}|${place.region}`,
      );
    assert.equal(new Set(placeKeys).size, placeKeys.length, selected.label);
  }
});

test("South African nearby searches omit the selected and in-place areas", () => {
  const cityAreas = new Set(
    suburbsOf(JOHANNESBURG).map(
      (place) => `${shortAreaName(place.label)}|${place.region}`,
    ),
  );
  const provinceAreas = new Set(
    provinceAreasOf(GAUTENG).map(
      (place) => `${shortAreaName(place.label)}|${place.region}`,
    ),
  );
  const cityNearby = nearbyAreas(southAfricanCampaign(JOHANNESBURG));
  const provinceNearby = nearbyAreas(southAfricanCampaign(GAUTENG));

  assert.ok(
    cityNearby.every((place) => shortAreaName(place.label) !== "Johannesburg"),
  );
  assert.ok(
    cityNearby.every(
      (place) =>
        !cityAreas.has(`${shortAreaName(place.label)}|${place.region}`),
    ),
  );
  assert.ok(
    provinceNearby.every((place) => shortAreaName(place.label) !== "Gauteng"),
  );
  assert.ok(
    provinceNearby.every(
      (place) =>
        !provinceAreas.has(`${shortAreaName(place.label)}|${place.region}`),
    ),
  );
});

test("searched places are skipped, and later Find more rounds keep moving outward", () => {
  const first = nearbyAreas(southAfricanCampaign(SANDTON))[0];
  const second = nearbyAreas(southAfricanCampaign(SANDTON))[1];
  const third = nearbyAreas(southAfricanCampaign(SANDTON))[2];
  const firstRound = southAfricanCampaign(SANDTON, 0, [
    { page: 1, area: first.label },
  ]);

  assert.equal(nextNearbyArea(firstRound)?.label, second.label);
  assert.deepEqual(nearbyAreasLeft(firstRound).slice(0, 2), [
    second.label,
    third.label,
  ]);

  const nextRound = southAfricanCampaign(SANDTON, 2, [
    { page: 1, area: first.label },
    { page: 2, area: second.label },
  ]);
  assert.equal(nextNearbyArea(nextRound)?.label, third.label);
  assert.ok(!nearbyAreasLeft(nextRound).includes(first.label));
  assert.ok(!nearbyAreasLeft(nextRound).includes(second.label));
});

test("the active but unsearched in-place area is first in the continuation preview", () => {
  const current = {
    id: "gauteng-round",
    status: "complete",
    location: GAUTENG.label,
    locationSelection: GAUTENG,
    target: 1_000,
    count: 82,
    budgetUsd: 3,
    spentUsd: 0.24,
    pagesFetched: 1,
    pagesInRound: 1,
    endReason: "approved_budget",
    exhausted: true,
    verticalId: "furniture-repair",
    pickedTags: [],
    searchWords: [],
    wordIndex: 0,
    suburbIndex: 1,
    areaIndex: 0,
    skip: 20,
    tagCursors: [],
    coverage: [],
    pageLog: [{ page: 1, area: GAUTENG.label }],
  };

  const continuation = continuationFor(current, 100);

  assert.equal(
    inSearchArea(current).location,
    "Johannesburg, Gauteng, South Africa",
  );
  assert.equal(
    continuation.nextAreas[0],
    "Johannesburg, Gauteng, South Africa",
  );
  assert.ok(continuation.nextAreas.some((area) => area.includes("Gauteng")));
});

test("a place without an attached list still has the old non-SA behavior", () => {
  const alone = {
    location: "New Zealand",
    locationSelection: {
      ...RICHARDS_BAY,
      label: "New Zealand",
      nearby: undefined,
    },
    pageLog: [],
  };
  assert.equal(inSearchArea(alone), alone);
  assert.equal(nextNearbyArea(alone), null);
  assert.deepEqual(areasSearched(alone), ["New Zealand"]);
  assert.equal(
    inSearchArea({ location: "Old", locationSelection: null }).location,
    "Old",
  );
});

test("a short area name is the part before the first comma", () => {
  assert.equal(shortAreaName("Durban, KwaZulu-Natal, South Africa"), "Durban");
  assert.equal(shortAreaName("South Africa"), "South Africa");
});
