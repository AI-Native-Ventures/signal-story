import assert from "node:assert/strict";
import test from "node:test";

import { provinceAreasOf, provinceFor } from "./discoveryProvinceAreas.ts";
import {
  inSearchArea,
  suburbAreas,
  suburbsLeft,
} from "./discoveryCampaignAreas.ts";
import { nextSearchFor } from "./discoveryCampaignSteps.ts";
import {
  currentSearchWord,
  repeatPageReason,
} from "./discoveryCampaignWords.ts";
import { suburbsOf } from "./discoveryCityAreas.ts";

const GAUTENG = {
  label: "Gauteng, South Africa",
  latitude: -26.27,
  longitude: 28.12,
  countryCode: "ZA",
  region: "Gauteng",
  kind: "region",
  boundingBox: null,
};

const CAPE_TOWN = {
  label: "Cape Town, Western Cape, South Africa",
  latitude: -33.9288301,
  longitude: 18.4172197,
  countryCode: "ZA",
  region: "Western Cape",
  kind: "city",
  boundingBox: null,
};

const RICHARDS_BAY = {
  label: "Richards Bay, KwaZulu-Natal, South Africa",
  latitude: -28.7807,
  longitude: 32.0383,
  countryCode: "ZA",
  region: "KwaZulu-Natal",
  kind: "city",
  boundingBox: null,
};

function campaign(locationSelection, overrides = {}) {
  return {
    id: "province-area-test",
    verticalId: "furniture-repair",
    location: locationSelection.label,
    locationSelection,
    areaIndex: 0,
    suburbIndex: 0,
    wordIndex: 0,
    searchWords: ["repair one", "repair two"],
    pickedTags: [],
    pendingPage: false,
    pendingTagCursors: null,
    tagCursors: [],
    skip: 0,
    count: 0,
    target: 1_000,
    exhausted: true,
    endReason: "provider_end",
    pageLog: [],
    nearbyApproved: false,
    ...overrides,
  };
}

const covered = (queryKey) => ({
  queryKey,
  nextSkip: 0,
  terminalReason: null,
});

test("province matching requires a South African geocoded region and exact name", () => {
  const provinces = [
    "Gauteng",
    "Western Cape",
    "KwaZulu-Natal",
    "Eastern Cape",
    "Free State",
    "Limpopo",
    "Mpumalanga",
    "North West",
    "Northern Cape",
  ];

  for (const name of provinces) {
    const place = { ...GAUTENG, label: `${name}, South Africa`, region: name };
    assert.equal(provinceFor(place)?.name, name, name);
  }

  assert.equal(
    provinceFor({
      ...GAUTENG,
      label: "Gauteng, South Africa",
      countryCode: "US",
    }),
    null,
  );
  assert.equal(
    provinceFor({ ...GAUTENG, label: "Gauteng, South Africa", kind: "city" }),
    null,
  );
  assert.equal(provinceFor(CAPE_TOWN), null);
});

test("Gauteng contains its named towns and reuses listed city suburb data once", () => {
  const places = provinceAreasOf(GAUTENG);
  const names = places.map((place) => place.label.split(",")[0]);
  const required = [
    "Johannesburg",
    "Soweto",
    "Sandton",
    "Randburg",
    "Roodepoort",
    "Midrand",
    "Pretoria",
    "Centurion",
    "Kempton Park",
    "Benoni",
    "Boksburg",
    "Germiston",
    "Alberton",
    "Edenvale",
    "Springs",
    "Brakpan",
    "Nigel",
    "Krugersdorp",
    "Randfontein",
    "Westonaria",
    "Vanderbijlpark",
    "Vereeniging",
    "Meyerton",
    "Bronkhorstspruit",
    "Cullinan",
  ];

  for (const name of required) assert.ok(names.includes(name), name);
  assert.ok(
    names.some((_name, index) =>
      places[index].label.includes(", Johannesburg, Gauteng, South Africa"),
    ),
    "Johannesburg suburb entries are reused",
  );
  assert.ok(
    places.some((place) =>
      place.label.includes(", Sandton, Gauteng, South Africa"),
    ),
    "Sandton suburb entries are reused",
  );
  assert.ok(
    places.some((place) =>
      place.label.includes(", Pretoria, Gauteng, South Africa"),
    ),
    "Pretoria suburb entries are reused",
  );
  assert.equal(
    new Set(names).size,
    names.length,
    "a town is not queried twice",
  );
  assert.ok(
    places.every((place) => place.kind === "city" || place.kind === "suburb"),
  );
  assert.ok(
    places.every(
      (place) =>
        place.label.endsWith(", Gauteng, South Africa") ||
        /, (Johannesburg|Sandton|Pretoria), Gauteng, South Africa$/.test(
          place.label,
        ),
    ),
  );
});

test("the real step functions search a province first, then each word through every area", () => {
  const areas = provinceAreasOf(GAUTENG);
  assert.ok(areas.length > 25);

  const searched = [];
  let current = campaign(GAUTENG);
  while (current) {
    const active = inSearchArea(current);
    searched.push([active.location, currentSearchWord(current)]);
    current = nextSearchFor(
      { ...current, exhausted: true, endReason: "provider_end" },
      covered,
    );
  }

  assert.deepEqual(searched.slice(0, 2), [
    [GAUTENG.label, "repair one"],
    [GAUTENG.label, "repair two"],
  ]);
  assert.deepEqual(searched.slice(2), [
    ...areas.map((place) => [place.label, "repair one"]),
    ...areas.map((place) => [place.label, "repair two"]),
  ]);
  assert.equal(current, null, "province steps do not request nearby approval");
});

test("remaining in-place areas follow the cursor even after the bounded log rolls over", () => {
  const areas = provinceAreasOf(GAUTENG);
  const cursor = areas.length - 30;
  assert.ok(cursor > 0);
  const completedLog = areas.slice(-25).map((place, index) => ({
    page: index + 1,
    area: place.label,
  }));

  assert.deepEqual(
    suburbsLeft(
      campaign(GAUTENG, {
        suburbIndex: cursor,
        wordIndex: 1,
        pageLog: completedLog,
      }),
    ),
    areas.slice(cursor).map((place) => place.label),
  );
  assert.deepEqual(
    suburbsLeft(
      campaign(GAUTENG, {
        suburbIndex: areas.length,
        wordIndex: 1,
        pageLog: completedLog,
      }),
    ),
    [],
  );
});

test("province town pages keep the existing later-word repeat rule", () => {
  const state = campaign(GAUTENG, { suburbIndex: 1, wordIndex: 0 });
  const area = inSearchArea(state).location;
  const prior = {
    page: 1,
    word: "repair one",
    area,
    placesReturned: 20,
    repeatedInCampaign: 5,
    stopReason: null,
  };
  const repeated = { ...prior, page: 2, repeatedInCampaign: 20 };

  assert.equal(repeatPageReason({ ...state, pageLog: [prior] }, null), null);
  assert.equal(
    repeatPageReason({ ...state, pageLog: [prior, repeated] }, null),
    "provider_end",
  );
});

test("non-province cities keep the existing suburb list and unlisted cities stay unchanged", () => {
  assert.deepEqual(provinceAreasOf(CAPE_TOWN), []);
  assert.deepEqual(suburbAreas(campaign(CAPE_TOWN)), suburbsOf(CAPE_TOWN));

  const unchanged = campaign(RICHARDS_BAY);
  const first = nextSearchFor(unchanged, covered);
  assert.equal(first?.wordIndex, 1);
  assert.equal(inSearchArea(first).location, RICHARDS_BAY.label);
  assert.equal(nextSearchFor(first, covered), null);
});
