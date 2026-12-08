import type { StoredCampaign } from "./discoveryCampaignStore";
import { suburbsOf } from "./discoveryCityAreas";
import { provinceAreasOf } from "./discoveryProvinceAreas";
import { distanceKm, type DiscoveryLocation } from "./discoveryLocation";
import {
  cacheNearbyAreas,
  cachedNearbyAreas,
} from "./discoveryNearbyAreaCache";
import { southAfricanPlaces } from "./discoverySouthAfricanPlaces";
import type { DiscoveryCoverage } from "./discoveryProvider";
import {
  cursorHasPages,
  discoveryCoverageKeys,
  normalizePickedTags,
  normalizeSearchWords,
} from "./discoverySearch";

/**
 * The areas one campaign can search: the place the owner chose, its in-place
 * areas (city suburbs or a province's towns and their listed suburbs), then
 * the nearby areas offered with it.
 *
 * In-place areas are part of the chosen place, so the run searches them by
 * itself once the whole-place searches run out. A campaign only ever enters a
 * nearby area after the owner said yes.
 */
type AreaCampaign = Pick<StoredCampaign, "location" | "locationSelection"> &
  Partial<Pick<StoredCampaign, "areaIndex" | "suburbIndex" | "pageLog">>;

const MAX_NEARBY_AREAS_PREVIEW = 6;

function withoutNearby(place: DiscoveryLocation): DiscoveryLocation {
  const { nearby: _nearby, ...rest } = place;
  return rest;
}

/** In-place areas in search order: a province's towns or a city's suburbs. */
export function suburbAreas(campaign: AreaCampaign): DiscoveryLocation[] {
  const provinceAreas = provinceAreasOf(campaign.locationSelection);
  return provinceAreas.length
    ? provinceAreas
    : suburbsOf(campaign.locationSelection);
}

function areaName(label: string): string {
  return shortAreaName(label).toLocaleLowerCase();
}

function normalizedName(value: string): string {
  return value
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLocaleLowerCase()
    .replace(/[^a-z0-9]+/g, " ")
    .trim();
}

function regionFromLabel(label: string): string {
  const parts = label.split(",").map((part) => part.trim());
  return parts.length >= 3 ? (parts.at(-2) ?? "") : "";
}

function placeKey(place: Pick<DiscoveryLocation, "label" | "region">): string {
  const region = place.region || regionFromLabel(place.label);
  return `${normalizedName(shortAreaName(place.label))}|${normalizedName(region)}`;
}

function placeKeyFromLabel(label: string): string {
  return placeKey({ label, region: regionFromLabel(label) });
}

/**
 * Nearby areas of the chosen place, nearest first. A nearby area that is one
 * of the city's own suburbs is left out: the suburb search already covers it.
 */
export function nearbyAreas(
  campaign: AreaCampaign,
): readonly DiscoveryLocation[] {
  const chosen = campaign.locationSelection;
  if (chosen?.countryCode === "ZA") {
    const cached = cachedNearbyAreas(chosen);
    if (cached) return cached;
    const inPlace = new Set(suburbAreas(campaign).map(placeKey));
    const chosenKey = placeKey(chosen);
    const closestByName = new Map<
      string,
      { place: DiscoveryLocation; order: number; distance: number }
    >();

    southAfricanPlaces.forEach((place, order) => {
      const key = placeKey(place);
      if (key === chosenKey || inPlace.has(key)) return;
      const candidate = {
        place,
        order,
        distance: distanceKm(chosen, place),
      };
      const current = closestByName.get(key);
      if (!current || candidate.distance < current.distance) {
        closestByName.set(key, candidate);
      }
    });

    const result = [...closestByName.values()]
      .sort(
        (left, right) =>
          left.distance - right.distance || left.order - right.order,
      )
      .map((entry) => entry.place);
    cacheNearbyAreas(chosen, result);
    return result;
  }
  if (!chosen?.nearby?.length) return [];
  const suburbs = new Set(
    suburbAreas(campaign).map((place) => areaName(place.label)),
  );
  return chosen.nearby
    .filter((place) => !suburbs.has(areaName(place.label)))
    .map((place, order) => ({
      place: withoutNearby(place),
      order,
      distance: distanceKm(chosen, place),
    }))
    .sort(
      (left, right) =>
        left.distance - right.distance || left.order - right.order,
    )
    .map((entry) => entry.place);
}

function areaIndexOf(
  campaign: AreaCampaign,
  areaCount = nearbyAreas(campaign).length,
): number {
  const index = Math.floor(campaign.areaIndex ?? 0);
  if (!Number.isFinite(index) || index < 0) return 0;
  return Math.min(index, areaCount);
}

function searchedNearbyKeys(campaign: AreaCampaign): Set<string> {
  return new Set(
    (campaign.pageLog ?? [])
      .map((entry) => entry.area)
      .filter((area): area is string => area !== undefined)
      .map(placeKeyFromLabel),
  );
}

function nextNearbyAreaIndex(
  campaign: AreaCampaign,
  areas = nearbyAreas(campaign),
): number {
  const searched = searchedNearbyKeys(campaign);
  let index = areaIndexOf(campaign, areas.length);
  while (index < areas.length && searched.has(placeKey(areas[index]))) {
    index += 1;
  }
  return index;
}

/**
 * A copy of the campaign whose location is the area it is searching now, for
 * building search requests and coverage keys. The campaign itself keeps the
 * chosen place, which is what the screens name.
 */
export function inSearchArea<T extends AreaCampaign>(campaign: T): T {
  const index = areaIndexOf(campaign);
  if (index === 0) {
    const suburb = suburbAreas(campaign)[suburbIndexOf(campaign) - 1];
    if (!suburb) return campaign;
    return { ...campaign, location: suburb.label, locationSelection: suburb };
  }
  const area = nearbyAreas(campaign)[index - 1];
  if (!area) return campaign;
  return { ...campaign, location: area.label, locationSelection: area };
}

/** 0 while the selected place is searched, k for its k-th in-place area. */
function suburbIndexOf(campaign: AreaCampaign): number {
  const index = Math.floor(campaign.suburbIndex ?? 0);
  if (!Number.isFinite(index) || index < 0) return 0;
  return Math.min(index, suburbAreas(campaign).length);
}

/** The nearby area the campaign would search next, or null when none is left. */
export function nextNearbyArea(
  campaign: AreaCampaign,
): DiscoveryLocation | null {
  const areas = nearbyAreas(campaign);
  return areas[nextNearbyAreaIndex(campaign, areas)] ?? null;
}

/** Labels of the nearby areas not searched yet, nearest first. */
export function nearbyAreasLeft(campaign: AreaCampaign): string[] {
  const areas = nearbyAreas(campaign);
  const searched = searchedNearbyKeys(campaign);
  return areas
    .slice(nextNearbyAreaIndex(campaign, areas))
    .filter((place) => !searched.has(placeKey(place)))
    .slice(0, MAX_NEARBY_AREAS_PREVIEW)
    .map((place) => place.label);
}

/**
 * Labels of every area this campaign fetched a page from, in the order it
 * reached them. An area it was moved to but has not searched yet is not
 * listed, and neither is one an earlier search had already finished.
 */
export function areasSearched(
  campaign: Pick<StoredCampaign, "location" | "pageLog">,
): string[] {
  const areas = campaign.pageLog.map(
    (entry) => entry.area ?? campaign.location,
  );
  return areas.length ? [...new Set(areas)] : [campaign.location];
}

/** "Durban, KwaZulu-Natal, South Africa" reads as "Durban" in one short line. */
export function shortAreaName(label: string): string {
  return label.split(",")[0]?.trim() || label.trim();
}

const AREA_END_REASONS: ReadonlySet<string> = new Set([
  "provider_end",
  "provider_ceiling",
  "provider_repeat",
]);

/** Whether the area being searched ran out before the target was reached. */
export function areaRanOut(
  campaign: Pick<
    StoredCampaign,
    "exhausted" | "count" | "target" | "endReason"
  >,
): boolean {
  return (
    campaign.exhausted &&
    campaign.count < campaign.target &&
    campaign.endReason !== null &&
    AREA_END_REASONS.has(campaign.endReason)
  );
}

/**
 * Whether a running campaign moves on to its next nearby area now. True only
 * after the owner said yes to nearby areas: without that answer a campaign
 * whose area ran out finishes and asks.
 */
export function movesToNextArea(campaign: StoredCampaign): boolean {
  return (
    campaign.nearbyApproved &&
    !campaign.pendingPage &&
    areaRanOut(campaign) &&
    nextNearbyArea(campaign) !== null
  );
}

type InPlaceAreaCampaign = AreaCampaign &
  Pick<StoredCampaign, "pickedTags"> &
  Partial<Pick<StoredCampaign, "searchWords" | "wordIndex">>;

/** How many searches one in-place area has: one per word or one for tags. */
function wordTurns(campaign: InPlaceAreaCampaign): number {
  if (normalizePickedTags(campaign.pickedTags).length > 0) return 1;
  return Math.max(1, normalizeSearchWords(campaign.searchWords).length);
}

function wordTurnOf(campaign: InPlaceAreaCampaign): number {
  const index = Math.floor(campaign.wordIndex ?? 0);
  if (!Number.isFinite(index) || index < 0) return 0;
  return Math.min(index, wordTurns(campaign) - 1);
}

/**
 * Where in-place area search goes after the current search runs out, or null
 * when nothing is left in the chosen city or province.
 *
 * The chosen place is searched with every word first (see
 * `discoveryCampaignWords.ts`). Then each word goes through every in-place
 * area before the next word starts.
 */
export function nextSuburbStep(
  campaign: InPlaceAreaCampaign,
): { suburbIndex: number; wordIndex: number } | null {
  if (areaIndexOf(campaign) > 0) return null;
  const count = suburbAreas(campaign).length;
  if (count === 0) return null;
  const suburb = suburbIndexOf(campaign);
  const word = wordTurnOf(campaign);
  if (suburb === 0) return { suburbIndex: 1, wordIndex: 0 };
  if (suburb < count) return { suburbIndex: suburb + 1, wordIndex: word };
  if (word + 1 < wordTurns(campaign)) {
    return { suburbIndex: 1, wordIndex: word + 1 };
  }
  return null;
}

/**
 * Labels of the in-place areas still ahead in the search order. The cursor is
 * authoritative so a bounded page log cannot make an old area look unsearched.
 */
export function suburbsLeft(
  campaign: InPlaceAreaCampaign & Pick<StoredCampaign, "pageLog">,
): string[] {
  const step = nextSuburbStep(campaign);
  if (step === null) return [];
  const labels = suburbAreas(campaign).map((place) => place.label);
  return labels.slice(step.suburbIndex - 1);
}

/** How many distinct in-place areas this campaign fetched a page from. */
export function suburbsSearched(
  campaign: AreaCampaign & Pick<StoredCampaign, "pageLog">,
): number {
  const inPlaceAreas = new Set(
    suburbAreas(campaign).map((place) => place.label),
  );
  return new Set(
    campaign.pageLog
      .map((entry) => entry.area)
      .filter(
        (area): area is string => area !== undefined && inPlaceAreas.has(area),
      ),
  ).size;
}

/**
 * Whether a running campaign goes on to its next in-place area now. No yes is
 * needed because these areas are inside the place the owner chose.
 */
export function movesToNextSuburb(campaign: StoredCampaign): boolean {
  if (
    campaign.pendingPage ||
    !areaRanOut(campaign) ||
    campaign.endReason === "provider_repeat" ||
    nextSuburbStep(campaign) === null
  ) {
    return false;
  }
  // The whole city goes through its own words first.
  return (
    suburbIndexOf(campaign) > 0 ||
    wordTurnOf(campaign) + 1 >= wordTurns(campaign)
  );
}

/** A fresh cursor for each search of a place, after what was covered before. */
function freshCursors(
  campaign: StoredCampaign,
  place: DiscoveryLocation,
  wordIndex: number,
  covered: (queryKey: string) => DiscoveryCoverage,
): {
  skip: number;
  tagCursors: Array<number | null>;
  hasPage: boolean;
} {
  const pickedTags = campaign.pickedTags ?? [];
  const coverage = discoveryCoverageKeys({
    verticalId: campaign.verticalId,
    pickedTags,
    searchWords: campaign.searchWords,
    wordIndex,
    location: place.label,
    locationSelection: place,
  }).map(covered);
  const skip = coverage[0]?.nextSkip ?? 0;
  const tagCursors = pickedTags.map((_, index) => {
    const stream = coverage[index];
    return stream &&
      stream.terminalReason === null &&
      cursorHasPages(stream.nextSkip)
      ? stream.nextSkip
      : null;
  });
  const hasPage = pickedTags.length
    ? tagCursors.some(cursorHasPages)
    : coverage[0]?.terminalReason === null && cursorHasPages(skip);
  return { skip, tagCursors, hasPage };
}

/**
 * The campaign as it starts its next in-place area search. A search an earlier
 * campaign on this device already covered to its end is entered and left at
 * once, so the run goes on to the one after it.
 */
export function enterNextSuburb(
  campaign: StoredCampaign,
  covered: (queryKey: string) => DiscoveryCoverage,
): StoredCampaign {
  const step = nextSuburbStep(campaign);
  if (!step) return campaign;
  const area = suburbAreas(campaign)[step.suburbIndex - 1];
  if (!area) return campaign;
  const { skip, tagCursors, hasPage } = freshCursors(
    campaign,
    area,
    step.wordIndex,
    covered,
  );
  // Only the page a search really ends on says so in Run details.
  const pageLog = campaign.pageLog.map((entry, index, all) =>
    index === all.length - 1 && entry.stopReason !== null
      ? { ...entry, stopReason: null }
      : entry,
  );
  return {
    ...campaign,
    suburbIndex: step.suburbIndex,
    wordIndex: step.wordIndex,
    skip,
    tagCursors,
    pageLog,
    pendingTagCursors: null,
    exhausted: !hasPage,
    endReason: hasPage ? null : "provider_end",
  };
}

/**
 * The campaign as it starts its next nearby area: fresh cursors for that
 * area's searches, taken from what earlier campaigns on this device already
 * covered there. An area that was covered to its end is entered and left at
 * once, so the run goes on to the one after it.
 */
export function enterNextArea(
  campaign: StoredCampaign,
  covered: (queryKey: string) => DiscoveryCoverage,
): StoredCampaign {
  const areas = nearbyAreas(campaign);
  const nextIndex = nextNearbyAreaIndex(campaign, areas);
  const area = areas[nextIndex];
  if (!area) return campaign;
  // A nearby area starts again with the campaign's first search word.
  const { skip, tagCursors, hasPage } = freshCursors(
    campaign,
    area,
    0,
    covered,
  );
  return {
    ...campaign,
    areaIndex: nextIndex + 1,
    wordIndex: 0,
    skip,
    tagCursors,
    pendingTagCursors: null,
    exhausted: !hasPage,
    endReason: hasPage ? null : "provider_end",
  };
}
