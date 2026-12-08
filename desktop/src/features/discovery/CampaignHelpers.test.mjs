import assert from "node:assert/strict";
import test from "node:test";

import {
  canFindMore,
  findMoreAreaPreview,
  runDescription,
  runTitle,
  searchedAreasLabel,
} from "./CampaignHelpers.ts";
import { MAX_PAGES } from "./discoveryCampaignContinuation.ts";

const DURBAN = "Durban, KwaZulu-Natal, South Africa";
const UMHLANGA = "Umhlanga, KwaZulu-Natal, South Africa";
const PINETOWN = "Pinetown, KwaZulu-Natal, South Africa";
const BALLITO = "Ballito, KwaZulu-Natal, South Africa";
const WESTVILLE = "Westville, KwaZulu-Natal, South Africa";

function campaign(overrides = {}) {
  return {
    status: "complete",
    endReason: "approved_budget",
    endNote: "A long reason that belongs in Run details, not on the card.",
    location: DURBAN,
    count: 50,
    target: 100,
    pagesFetched: 5,
    skippedDuplicates: 41,
    areasSearched: [DURBAN],
    nearbyAreasLeft: [],
    failureReason: null,
    ...overrides,
  };
}

test("the owner's Durban search: the card asks one short question before any nearby area", () => {
  const durban = campaign({
    count: 68,
    target: 200,
    pagesFetched: 6,
    skippedDuplicates: 28,
    endReason: "provider_end",
    nearbyAreasLeft: [UMHLANGA, PINETOWN, BALLITO],
  });

  assert.equal(runTitle(durban), "Found 68 of 200");
  assert.equal(
    runDescription(durban),
    "Durban has no more. Find more in Umhlanga, Pinetown and 1 more nearby area?",
  );
  assert.equal(canFindMore(durban), true);
  assert.equal(searchedAreasLabel(durban), DURBAN);
});

test("the nearby areas are named in full when there are one or two", () => {
  const base = { endReason: "provider_end", areasSearched: [DURBAN] };
  assert.equal(
    runDescription(campaign({ ...base, nearbyAreasLeft: [UMHLANGA] })),
    "Durban has no more. Find more in Umhlanga?",
  );
  assert.equal(
    runDescription(
      campaign({ ...base, nearbyAreasLeft: [UMHLANGA, PINETOWN] }),
    ),
    "Durban has no more. Find more in Umhlanga and Pinetown?",
  );
  assert.equal(
    runDescription(
      campaign({
        ...base,
        nearbyAreasLeft: [UMHLANGA, PINETOWN, BALLITO, WESTVILLE],
      }),
    ),
    "Durban has no more. Find more in Umhlanga, Pinetown and 2 more nearby areas?",
  );
});

test("part way through the nearby areas the card names the area that just ran out", () => {
  const partWay = campaign({
    endReason: "provider_end",
    areasSearched: [DURBAN, UMHLANGA],
    nearbyAreasLeft: [PINETOWN],
  });

  assert.equal(
    runDescription(partWay),
    "Umhlanga has no more. Find more in Pinetown?",
  );
  assert.equal(searchedAreasLabel(partWay), "Durban + 1 nearby area");
  assert.equal(
    searchedAreasLabel(
      campaign({ areasSearched: [DURBAN, UMHLANGA, PINETOWN] }),
    ),
    "Durban + 2 nearby areas",
  );
});

test("when no areas remain the card says so and still offers Find more", () => {
  const alone = campaign({ endReason: "provider_end" });
  assert.equal(
    runDescription(alone),
    "Durban has no more. Try another business type or area.",
  );
  assert.equal(canFindMore(alone), true);

  const everywhere = campaign({
    endReason: "provider_end",
    areasSearched: [DURBAN, UMHLANGA, PINETOWN],
  });
  assert.equal(
    runDescription(everywhere),
    "Durban and its nearby areas have no more. Try another business type.",
  );
  assert.equal(canFindMore(everywhere), true);
});

test("the approved results are used: leads already owned are free, and the card asks for the rest", () => {
  const stoppedShort = campaign();

  assert.equal(runTitle(stoppedShort), "Found 50 of 100");
  assert.equal(
    runDescription(stoppedShort),
    "41 were already in your Leads and are free. Find the other 50?",
  );
  assert.equal(canFindMore(stoppedShort), true);
  assert.equal(
    runDescription(campaign({ skippedDuplicates: 0 })),
    "Find the other 50?",
  );
});

test("a page limit ends this round but Find more can start another", () => {
  const capped = campaign({
    pagesFetched: MAX_PAGES,
    endReason: "provider_end",
    nearbyAreasLeft: [UMHLANGA],
  });

  assert.equal(
    runDescription(capped),
    `This search round reached its limit of ${MAX_PAGES} pages. Find more starts another round.`,
  );
  assert.equal(canFindMore(capped), true);
});

test("repeating results can be tried again from the next page", () => {
  const repeating = campaign({ endReason: "provider_repeat" });

  assert.equal(
    runDescription(repeating),
    "Results started repeating. Find more tries the next page.",
  );
  assert.equal(canFindMore(repeating), true);
});

test("a search that found everything asked for is complete", () => {
  const full = campaign({
    count: 100,
    endReason: "target_reached",
    endNote: null,
  });

  assert.equal(runTitle(full), "Search complete");
  assert.equal(runDescription(full), "100 prospects found · 100 requested");
  assert.equal(canFindMore(full), true);
});

test("an older saved search without a recorded reason keeps its saved note", () => {
  const legacy = campaign({ endReason: null, endNote: "Saved note." });

  assert.equal(runTitle(legacy), "Found 50 of 100");
  assert.equal(runDescription(legacy), "Saved note.");
  assert.equal(canFindMore(legacy), true);
});

test("every other run state keeps its own title", () => {
  const titles = {
    running: "Finding prospects",
    paused: "Search paused",
    failed: "Search interrupted",
    cancelled: "Search cancelled",
  };

  for (const [status, title] of Object.entries(titles)) {
    assert.equal(runTitle(campaign({ status })), title, status);
    assert.equal(canFindMore(campaign({ status })), false, status);
  }
});

test("Find more previews in-place areas before nearby areas", () => {
  assert.deepEqual(
    findMoreAreaPreview({
      suburbsLeft: ["Benoni, Gauteng, South Africa"],
      nearbyAreasLeft: [
        "Springs, Gauteng, South Africa",
        "Soweto, Gauteng, South Africa",
      ],
    }),
    [
      "Benoni, Gauteng, South Africa",
      "Springs, Gauteng, South Africa",
      "Soweto, Gauteng, South Africa",
    ],
  );
  assert.equal(
    findMoreAreaPreview({
      suburbsLeft: Array.from({ length: 8 }, (_, index) => `Town ${index}`),
      nearbyAreasLeft: ["Nearby"],
    }).length,
    6,
  );
});

test("a city searched suburb by suburb: the card counts the suburbs apart from nearby areas", () => {
  const suburbs = ["Sandton", "Randburg", "Soweto"].map(
    (name) => `${name}, Johannesburg, Gauteng, South Africa`,
  );
  const jhb = "Johannesburg, Gauteng, South Africa";
  const base = { location: jhb, endReason: "provider_end" };
  assert.equal(
    searchedAreasLabel(
      campaign({
        ...base,
        areasSearched: [jhb, ...suburbs],
        suburbsSearched: 3,
      }),
    ),
    "Johannesburg + 3 suburbs",
  );
  assert.equal(
    searchedAreasLabel(
      campaign({
        ...base,
        areasSearched: [jhb, suburbs[0], "Kempton Park, Gauteng, South Africa"],
        suburbsSearched: 1,
      }),
    ),
    "Johannesburg + 1 suburb + 1 nearby area",
  );
  const done = campaign({
    ...base,
    areasSearched: [jhb, ...suburbs],
    suburbsSearched: 3,
    suburbsLeft: [],
    nearbyAreasLeft: [],
  });
  assert.equal(
    runDescription(done),
    "Johannesburg and its suburbs have no more. Try another business type.",
  );
  assert.equal(canFindMore(done), true);
  const old = campaign({
    ...base,
    areasSearched: [jhb],
    suburbsSearched: 0,
    suburbsLeft: suburbs,
  });
  assert.equal(
    runDescription(old),
    "Johannesburg has no more in one search. Find more in Sandton, Randburg and 1 more suburb?",
  );
  assert.equal(canFindMore(old), true);
});

test("a province with areas left reports remaining towns, not a false province end", () => {
  const gauteng = "Gauteng, South Africa";
  const unfinished = campaign({
    location: gauteng,
    locationSelection: {
      label: gauteng,
      latitude: -26.27,
      longitude: 28.12,
      countryCode: "ZA",
      region: "Gauteng",
      kind: "region",
      boundingBox: null,
    },
    endReason: "provider_end",
    areasSearched: ["Kempton Park, Gauteng, South Africa"],
    suburbsLeft: [
      "Johannesburg, Gauteng, South Africa",
      "Soweto, Gauteng, South Africa",
      "Sandton, Gauteng, South Africa",
    ],
    suburbsSearched: 0,
  });

  assert.equal(
    runDescription(unfinished),
    "The Gauteng-wide search ended. Still to search in Johannesburg, Soweto and 1 more area.",
  );
  assert.doesNotMatch(runDescription(unfinished), /Gauteng has no more/);
  assert.equal(searchedAreasLabel(unfinished), gauteng);
  assert.equal(canFindMore(unfinished), true);
});

test("a finished province keeps its existing no-more wording and labels its areas accurately", () => {
  const gauteng = "Gauteng, South Africa";
  const done = campaign({
    location: gauteng,
    locationSelection: {
      label: gauteng,
      latitude: -26.27,
      longitude: 28.12,
      countryCode: "ZA",
      region: "Gauteng",
      kind: "region",
      boundingBox: null,
    },
    endReason: "provider_end",
    areasSearched: [
      "Randfontein, Gauteng, South Africa",
      "Benoni, Gauteng, South Africa",
      "Boksburg, Gauteng, South Africa",
    ],
    suburbsLeft: [],
    suburbsSearched: 2,
  });

  assert.equal(
    runDescription(done),
    "Gauteng has no more. Try another business type or area.",
  );
  assert.equal(searchedAreasLabel(done), "Gauteng + 2 areas");
  assert.equal(canFindMore(done), true);
});

test("a repeating province query reports the paging issue while areas remain", () => {
  const gauteng = "Gauteng, South Africa";
  assert.equal(
    runDescription(
      campaign({
        location: gauteng,
        locationSelection: {
          label: gauteng,
          latitude: -26.27,
          longitude: 28.12,
          countryCode: "ZA",
          region: "Gauteng",
          kind: "region",
          boundingBox: null,
        },
        endReason: "provider_repeat",
        suburbsLeft: ["Johannesburg, Gauteng, South Africa"],
      }),
    ),
    "Results started repeating. Find more tries the next page.",
  );
});
