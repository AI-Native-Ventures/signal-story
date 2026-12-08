// When the place the owner chose runs out before the target, the search stops
// and asks. It never enters a nearby area by itself. One yes covers the nearby
// areas, nearest first, in the same campaign.
//
// Owner incident, 13 Nov 2026: "Real Estate Agents and Brokers" in Durban,
// 200 asked. Maps listed 107 there, so the run ended at 68 new leads and the
// only way on was a row of links that each started a separate campaign.
//
// Durban itself now searches its own suburbs before it asks (see
// discoveryCitySuburbs.test.mjs, 18 Nov 2026). These tests keep the incident's
// numbers in a town with no suburb list, so they test the nearby rules alone.
import assert from "node:assert/strict";
import test from "node:test";

import { nearbyAreas } from "./discoveryCampaignAreas.ts";
import { parseStoredState } from "./discoveryCampaignStore.ts";
import { createDiscoveryController } from "./realDiscoveryProvider.ts";

const OWNER = "a".repeat(64);

const RICHARDS_BAY = "Richards Bay, KwaZulu-Natal, South Africa";

const INPUT = {
  name: "Richards Bay estate agents",
  audience: "businesses",
  industryId: "real-estate",
  industryName: "Real Estate",
  verticalId: "real-estate-agents-and-brokers",
  verticalName: "Real Estate Agents and Brokers",
  location: RICHARDS_BAY,
  locationSelection: {
    label: RICHARDS_BAY,
    latitude: -28.7807,
    longitude: 32.0383,
    countryCode: "ZA",
    region: "KwaZulu-Natal",
    kind: "city",
    boundingBox: null,
    // The South African bundle takes precedence over this older picker list.
    nearby: [
      {
        label: "Mtunzini, KwaZulu-Natal, South Africa",
        latitude: -28.95,
        longitude: 31.75,
        countryCode: "ZA",
        region: "KwaZulu-Natal",
        kind: "suburb",
        boundingBox: null,
      },
    ],
  },
  target: 200,
  criteria: "",
};

const NEARBY_AREAS = nearbyAreas({
  location: INPUT.location,
  locationSelection: INPUT.locationSelection,
});
const [FIRST_NEARBY, SECOND_NEARBY, THIRD_NEARBY] = NEARBY_AREAS.map(
  (area) => area.label,
);

/** How many businesses Maps lists for the search in each area. */
const LISTED = {
  [RICHARDS_BAY]: 107,
  [FIRST_NEARBY]: 30,
  [SECOND_NEARBY]: 60,
  [THIRD_NEARBY]: 100,
};

const NON_ZA_LOCATION = "Rotorua, Bay of Plenty, New Zealand";
const NON_ZA_SELECTION = {
  label: NON_ZA_LOCATION,
  latitude: -38.1368,
  longitude: 176.2497,
  countryCode: "NZ",
  region: "Bay of Plenty",
  kind: "city",
  boundingBox: null,
  nearby: [
    {
      label: "Ngongotaha, Bay of Plenty, New Zealand",
      latitude: -38.08,
      longitude: 176.21,
      countryCode: "NZ",
      region: "Bay of Plenty",
      kind: "suburb",
      boundingBox: null,
    },
    {
      label: "Lake Okareka, Bay of Plenty, New Zealand",
      latitude: -38.2,
      longitude: 176.32,
      countryCode: "NZ",
      region: "Bay of Plenty",
      kind: "suburb",
      boundingBox: null,
    },
    {
      label: "Mamaku, Bay of Plenty, New Zealand",
      latitude: -38.09,
      longitude: 176,
      countryCode: "NZ",
      region: "Bay of Plenty",
      kind: "suburb",
      boundingBox: null,
    },
  ],
};
const NON_ZA_INPUT = {
  ...INPUT,
  location: NON_ZA_LOCATION,
  locationSelection: NON_ZA_SELECTION,
};
const NON_ZA_NEARBY = nearbyAreas({
  location: NON_ZA_LOCATION,
  locationSelection: NON_ZA_SELECTION,
});
const [NON_ZA_FIRST, NON_ZA_SECOND, NON_ZA_THIRD] = NON_ZA_NEARBY.map(
  (area) => area.label,
);

function place(area, n) {
  const short = area.split(",")[0];
  return {
    placeId: `${short}-${n}`,
    name: `${short} Estates ${n}`,
    category: "Real estate agency",
    subtypes: null,
    address: `${n} Main Road`,
    city: short,
    state: "KwaZulu-Natal",
    country: "South Africa",
    phone: "+27 31 555 0100",
    website: null,
    email: null,
    rating: 4.5,
    reviews: 10,
    latitude: null,
    longitude: null,
    mapsUrl: null,
    description: null,
    businessStatus: null,
  };
}

/**
 * The campaign's first search word. These tests are about areas, so Maps
 * lists businesses for that word only and nothing for the type's other words.
 */
const FIRST_WORD = "Real Estate Agents and Brokers";

/** One 20-place page of an area's list, as the relay returns it. */
function areaPage(request, listed = LISTED) {
  const total =
    request.query === FIRST_WORD ? (listed[request.location] ?? 0) : 0;
  const from = request.skip;
  const count = Math.max(0, Math.min(20, total - from));
  return {
    provider: "outscraper",
    places: Array.from({ length: count }, (_, index) =>
      place(request.location, from + index + 1),
    ),
    estimatedCostUsd: count > 0 ? 0.06 : 0,
    nextSkip: from + 20 < total ? from + 20 : null,
  };
}

function harness(options = {}) {
  const storageMap = options.storageMap ?? new Map();
  const log = { searches: [], publishes: [], posts: [] };
  const context = {
    channelId: "sales-channel",
    communityId: "community-1",
    pubkey: OWNER,
    displayName: "Basheer",
    existingProspectIds: new Set(),
    existingNames: new Set(),
  };
  let ids = options.firstId ?? 0;
  const controller = createDiscoveryController({
    storage: {
      getItem: (key) => storageMap.get(key) ?? null,
      setItem: (key, value) => {
        storageMap.set(key, value);
      },
    },
    storageKey: "test-key",
    nowSeconds: () => 1_700_000_000,
    newId: () => {
      ids += 1;
      return `camp-${ids}`;
    },
    sleep: async () => {},
    getOwnerPubkey: async () => OWNER,
    resolveContext: async () => context,
    search: async (request) => {
      log.searches.push(request);
      return areaPage(request, options.listed);
    },
    prospectId: async (candidate) => `id-${candidate.placeId}`,
    publishProspect: async (input) => {
      log.publishes.push(input.changes);
    },
    postToSales: async (input) => {
      log.posts.push(input.content);
    },
    leadLink: (id) => `buzz://lead/${id}`,
  });
  return { controller, log, storageMap };
}

function stored(storageMap) {
  return parseStoredState(storageMap.get("test-key") ?? null);
}

/** The areas asked for, in order, each named once per run of requests. */
function areasAsked(log) {
  const areas = [];
  for (const request of log.searches) {
    if (areas.at(-1) !== request.location) areas.push(request.location);
  }
  return areas;
}

/** Page offsets that returned businesses for one area, in the order asked. */
function pagesAsked(log, area) {
  return log.searches
    .filter(
      (request) => request.location === area && request.query === FIRST_WORD,
    )
    .map((request) => request.skip);
}

test("the chosen place runs out: the search stops and asks, and searches no other area", async () => {
  const { controller, log, storageMap } = harness();
  await controller.start(INPUT);
  await controller.whenIdle();

  const ended = controller.getCurrent();
  assert.equal(ended.status, "complete");
  assert.equal(ended.endReason, "provider_end");
  assert.equal(ended.count, 107);
  assert.deepEqual(
    areasAsked(log),
    [RICHARDS_BAY],
    "no nearby area is searched without the owner's yes",
  );
  assert.deepEqual(ended.areasSearched, [RICHARDS_BAY]);
  assert.deepEqual(
    ended.nearbyAreasLeft,
    NEARBY_AREAS.slice(0, 6).map((area) => area.label),
    "the bundled South African places are offered nearest first",
  );
  assert.equal(stored(storageMap).campaigns[0].nearbyApproved, false);

  const ask = controller.getContinuation();
  assert.equal(ask.state, "ready");
  assert.deepEqual(
    ask.nearbyAreas,
    NEARBY_AREAS.slice(0, 6).map((area) => area.label),
  );
  assert.equal(ask.remainingTarget, 93);

  // Opening the app again must not turn the question into a yes.
  const reopened = harness({ storageMap });
  await reopened.controller.whenIdle();
  assert.equal(reopened.controller.getCurrent().status, "complete");
  assert.deepEqual(reopened.log.searches, []);
});

test("one yes continues in the same campaign through the nearby areas, nearest first", async () => {
  const { controller, log, storageMap } = harness();
  await controller.start(INPUT);
  await controller.whenIdle();
  const campaignId = controller.getCurrent().id;
  log.searches.length = 0;

  await controller.continueCampaign();
  await controller.whenIdle();

  // The yes covers the pages the other 93 need: five. Two finish the nearest
  // place, three finish the second, then the approved results are used.
  const paused = controller.getCurrent();
  assert.equal(paused.id, campaignId, "no second campaign is created");
  assert.equal(stored(storageMap).campaigns.length, 1);
  assert.equal(paused.status, "complete");
  assert.equal(paused.endReason, "approved_budget");
  assert.equal(paused.count, 107 + 30 + 60);
  assert.deepEqual(
    areasAsked(log),
    [FIRST_NEARBY, SECOND_NEARBY],
    "the nearest area ran out and the second followed without another question",
  );
  assert.equal(
    pagesAsked(log, FIRST_NEARBY)[0],
    0,
    "a new area starts at page 1",
  );
  assert.equal(pagesAsked(log, SECOND_NEARBY)[0], 0);
  assert.deepEqual(
    paused.areasSearched,
    [RICHARDS_BAY, FIRST_NEARBY, SECOND_NEARBY],
    "the third area is next, but no page was fetched there, so it is not listed",
  );
  // Pages that listed businesses. Each area also has one empty page for each
  // of the type's other search words, which these tests give no results.
  assert.deepEqual(
    paused.runLog
      .filter((entry) => entry.placesReturned > 0)
      .map((entry) => entry.area),
    [
      ...Array(6).fill(RICHARDS_BAY),
      ...Array(2).fill(FIRST_NEARBY),
      ...Array(3).fill(SECOND_NEARBY),
    ],
  );

  // The approved results are used, so it asks again. That yes continues in
  // the third nearby area until the 200 are found.
  log.searches.length = 0;
  await controller.continueCampaign();
  await controller.whenIdle();
  const done = controller.getCurrent();
  assert.equal(done.id, campaignId);
  assert.equal(done.status, "complete");
  assert.equal(done.endReason, "target_reached");
  assert.equal(done.count, 200);
  // The approved results ran out before the second area's other search words
  // were asked. They are asked first, then the third nearby area.
  assert.deepEqual(areasAsked(log), [SECOND_NEARBY, THIRD_NEARBY]);
  assert.deepEqual(
    pagesAsked(log, SECOND_NEARBY),
    [],
    "no second-area page is bought twice",
  );
  assert.equal(pagesAsked(log, THIRD_NEARBY)[0], 0);
  assert.deepEqual(done.areasSearched, [
    RICHARDS_BAY,
    FIRST_NEARBY,
    SECOND_NEARBY,
    THIRD_NEARBY,
  ]);

  const ids = log.publishes.map((changes) => changes.prospectId);
  assert.equal(new Set(ids).size, ids.length, "nothing is saved twice");
  assert.equal(ids.length, 200);
});

test("after a restart the campaign continues in the nearby area it had reached", async () => {
  // Empangeni lists 100 here, so the approved pages run out in the middle of it.
  const listed = { ...LISTED, [SECOND_NEARBY]: 100 };
  const first = harness({ listed });
  await first.controller.start(INPUT);
  await first.controller.whenIdle();
  await first.controller.continueCampaign();
  await first.controller.whenIdle();
  assert.deepEqual(first.controller.getCurrent().areasSearched, [
    RICHARDS_BAY,
    FIRST_NEARBY,
    SECOND_NEARBY,
  ]);
  first.controller.dispose();

  const second = harness({
    storageMap: first.storageMap,
    firstId: 10,
    listed,
  });
  await second.controller.whenIdle();
  const reopened = second.controller.getCurrent();
  assert.deepEqual(reopened.areasSearched, [
    RICHARDS_BAY,
    FIRST_NEARBY,
    SECOND_NEARBY,
  ]);
  assert.equal(reopened.endReason, "approved_budget");
  assert.deepEqual(second.log.searches, [], "reopening searches nothing");

  await second.controller.continueCampaign();
  await second.controller.whenIdle();
  assert.equal(second.log.searches[0].location, SECOND_NEARBY);
  assert.equal(second.log.searches[0].skip, 60);
  assert.equal(
    second.log.searches[0].coordinates,
    undefined,
    "the area is searched by its name as a whole, not from one point",
  );
  assert.ok(
    second.log.searches.every((request) => request.location !== RICHARDS_BAY),
    "Richards Bay is not searched again",
  );
});

test("when every nearby area has run out too, the search says so and offers nothing more", async () => {
  // 107 + 30 + 20 + 10 is fewer than the 200 asked for.
  const listed = {
    [NON_ZA_LOCATION]: 107,
    [NON_ZA_FIRST]: 30,
    [NON_ZA_SECOND]: 20,
    [NON_ZA_THIRD]: 10,
  };
  const { controller, log } = harness({ listed });
  await controller.start(NON_ZA_INPUT);
  await controller.whenIdle();
  await controller.continueCampaign();
  await controller.whenIdle();

  const done = controller.getCurrent();
  assert.equal(done.status, "complete");
  assert.equal(done.endReason, "provider_end");
  assert.equal(done.count, 167);
  assert.deepEqual(areasAsked(log).slice(1), [
    NON_ZA_FIRST,
    NON_ZA_SECOND,
    NON_ZA_THIRD,
  ]);
  assert.deepEqual(done.nearbyAreasLeft, []);
  const ask = controller.getContinuation();
  assert.equal(ask.state, "unavailable");
  assert.equal(ask.nearbyAreas, undefined);
  assert.match(ask.message, /or its nearby areas/);
  await assert.rejects(controller.continueCampaign(), /nearby areas/);
});

test("a non-South-African place without geocoder nearby areas offers nothing more", async () => {
  const { controller, log } = harness();
  await controller.start({
    ...NON_ZA_INPUT,
    locationSelection: { ...NON_ZA_SELECTION, nearby: undefined },
  });
  await controller.whenIdle();

  const done = controller.getCurrent();
  assert.equal(done.endReason, "provider_end");
  assert.deepEqual(done.nearbyAreasLeft, []);
  assert.equal(controller.getContinuation().state, "unavailable");
  assert.deepEqual(areasAsked(log), [NON_ZA_LOCATION]);
});

test("a nearby area an earlier search already finished is not bought again", async () => {
  const { controller, log } = harness();
  // The owner searched the nearest area by itself first, to its end.
  await controller.start({
    ...INPUT,
    name: `${FIRST_NEARBY.split(",")[0]} estate agents`,
    location: FIRST_NEARBY,
    locationSelection: NEARBY_AREAS[0],
    target: 100,
  });
  await controller.whenIdle();
  assert.equal(controller.getCurrent().endReason, "provider_end");

  await controller.start(INPUT);
  await controller.whenIdle();
  log.searches.length = 0;
  await controller.continueCampaign();
  await controller.whenIdle();

  assert.ok(
    log.searches.every((request) => request.location !== FIRST_NEARBY),
    "the nearest area was covered to its end, so the yes goes to the next place",
  );
  assert.equal(log.searches[0].location, SECOND_NEARBY);
  assert.ok(
    !controller.getCurrent().areasSearched.includes(FIRST_NEARBY),
    "an area this campaign fetched nothing from is not listed as searched",
  );
});
