import {
  inSearchArea,
  nearbyAreasLeft,
  suburbsLeft,
} from "./discoveryCampaignAreas";
import type { StoredCampaign } from "./discoveryCampaignStore";
import type {
  DiscoveryContinuation,
  DiscoveryCoverage,
} from "./discoveryProvider";
import {
  SEARCH_PAGE_SIZE,
  cursorHasPages,
  discoveryCoverageKeys,
  QUERY_PLACE_CEILING,
} from "./discoverySearch";

/**
 * Hard ceiling on search pages per campaign. The approved amount is what
 * limits spending; this only bounds the run. Cities searched suburb by
 * suburb and provinces searched town by town can ask many short pages. An
 * in-place area often lists fewer than 20 places for a word. Until 18 Nov
 * 2026 the limit was 25 pages.
 */
export const MAX_PAGES = 150;
/** A 20-place provider page is approximately US$0.06. */
export const BUDGET_USD_PER_PROSPECT = 0.003;
export const PAGE_BUDGET_USD = SEARCH_PAGE_SIZE * BUDGET_USD_PER_PROSPECT;
export const BUDGET_EPSILON_USD = 0.0001;
export const DEFAULT_FIND_MORE_COUNT = 100;
export const MAX_FIND_MORE_COUNT = 2_000;

export function validFindMoreCount(count: number): boolean {
  return Number.isInteger(count) && count >= 1 && count <= MAX_FIND_MORE_COUNT;
}

/** What the owner is charged: new prospects only, never results they own. */
export function newProspectsCostUsd(count: number): number {
  return roundUsd(Math.max(0, count) * BUDGET_USD_PER_PROSPECT);
}

export function roundUsd(value: number): number {
  return Math.round(value * 10_000) / 10_000;
}

/** The vertical as it reads inside a sentence ("Restaurants" to "restaurants"). */
function inSentence(name: string): string {
  const trimmed = name.trim();
  if (trimmed.length > 1 && trimmed[1] === trimmed[1]?.toLocaleUpperCase()) {
    return trimmed;
  }
  // A name written in title case ("Real Estate Agents and Brokers") reads as
  // a mistake with only its first letter lowered, so it is left as written.
  const laterWordIsCapitalised = trimmed
    .split(/\s+/)
    .slice(1)
    .some((word) => /^\p{Lu}/u.test(word));
  if (laterWordIsCapitalised) return trimmed;
  return `${trimmed.charAt(0).toLocaleLowerCase()}${trimmed.slice(1)}`;
}

function pages(count: number): string {
  return `${count} ${count === 1 ? "page" : "pages"}`;
}

/**
 * Why a finished run is below its target, in plain words; null when the target
 * was reached. Shown on the campaign card and in the Sales message.
 */
export function buildEndNote(
  campaign: Pick<
    StoredCampaign,
    | "count"
    | "target"
    | "exhausted"
    | "pagesFetched"
    | "verticalName"
    | "location"
    | "pickedTags"
    | "endReason"
  > &
    Partial<Pick<StoredCampaign, "skippedDuplicates" | "pagesInRound">>,
): string | null {
  if (campaign.count >= campaign.target) return null;
  const what = inSentence(campaign.verticalName) || "results";
  switch (campaign.endReason) {
    case "provider_repeat":
      return `Page ${campaign.pagesFetched} repeated businesses this search had already found, so it stopped before paying for more. Find more tries again from the next page, or search a nearby area.`;
    case "provider_ceiling":
      return `This search reached the 400 businesses Maps returns for one search in ${campaign.location}. Search a nearby area or use another tag.`;
    case "provider_end": {
      const tagged = (campaign.pickedTags ?? []).length > 0;
      return `Maps returned no more results after ${pages(campaign.pagesFetched)} for ${what}${tagged ? " with these tags" : ""} in ${campaign.location}. Search a nearby area or use another tag.`;
    }
    case "approved_budget":
      return approvedResultsUsedNote(campaign);
    case "target_reached":
      return null;
    default:
      return campaign.exhausted
        ? "This saved search stopped before its target and did not record why. Find more continues from where it stopped, or search a nearby area."
        : approvedResultsUsedNote(campaign);
  }
}

/**
 * The owner pays for new prospects only. When the results they approved are
 * used up and some were already theirs, the run stops and asks before it
 * fetches more; continuing costs them nothing extra.
 */
function approvedResultsUsedNote(
  campaign: Pick<StoredCampaign, "count" | "target" | "pagesFetched"> &
    Partial<Pick<StoredCampaign, "skippedDuplicates" | "pagesInRound">>,
): string {
  if ((campaign.pagesInRound ?? campaign.pagesFetched) >= MAX_PAGES) {
    return `This search round reached its limit of ${MAX_PAGES} pages. Find more starts another round.`;
  }
  const remaining = Math.max(0, campaign.target - campaign.count);
  const owned = campaign.skippedDuplicates ?? 0;
  const ownedNote =
    owned > 0
      ? ` ${owned} ${owned === 1 ? "was" : "were"} already in your Leads and ${owned === 1 ? "is" : "are"} not charged.`
      : "";
  return `The results you approved were used after ${campaign.pagesFetched} ${campaign.pagesFetched === 1 ? "page" : "pages"}.${ownedNote} Keep searching for the other ${remaining}? Find more continues this search at no extra cost.`;
}

function cappedCursor(cursor: number): number {
  return Math.min(QUERY_PLACE_CEILING, Math.max(0, cursor));
}

type ContinuationCursors = {
  skip: number;
  tagCursors: Array<number | null>;
  coverage: DiscoveryCoverage[];
};

/** Restores a false provider-repeat stop from its durable page boundaries. */
export function continuationCursors(
  campaign: StoredCampaign,
): ContinuationCursors {
  const keys = discoveryCoverageKeys({
    verticalId: campaign.verticalId,
    pickedTags: campaign.pickedTags,
    searchWords: campaign.searchWords,
    wordIndex: campaign.wordIndex,
    location: campaign.location,
    locationSelection: campaign.locationSelection,
  });
  const priorCoverage = new Map(
    campaign.coverage.map((entry) => [entry.queryKey, entry]),
  );
  const wasProviderRepeat = new Set(
    campaign.coverage
      .filter((entry) => entry.terminalReason === "provider_repeat")
      .map((entry) => entry.queryKey),
  );
  const coverage = campaign.coverage.map((entry) =>
    entry.terminalReason === "provider_repeat"
      ? { ...entry, terminalReason: null }
      : { ...entry },
  );
  const tagged = (campaign.pickedTags ?? []).length > 0;
  if (!tagged) {
    const queryKey = keys[0];
    // A campaign with search words fetched its pages across several words, so
    // its page count says nothing about one word: its saved cursor does.
    const skip = (campaign.searchWords ?? []).length
      ? cappedCursor(
          (queryKey ? priorCoverage.get(queryKey)?.nextSkip : undefined) ??
            campaign.skip,
        )
      : cappedCursor(campaign.pagesFetched * SEARCH_PAGE_SIZE);
    const index = coverage.findIndex((entry) => entry.queryKey === queryKey);
    const resumed = { queryKey, nextSkip: skip, terminalReason: null };
    if (index >= 0) coverage[index] = resumed;
    else coverage.push(resumed);
    return { skip, tagCursors: [], coverage };
  }

  const tagCursors = (campaign.pickedTags ?? []).map((_, index) => {
    const queryKey = keys[index];
    const coverageEntry = queryKey ? priorCoverage.get(queryKey) : null;
    if (queryKey && wasProviderRepeat.has(queryKey)) {
      return cappedCursor(coverageEntry?.nextSkip ?? 0);
    }
    return campaign.tagCursors[index] ?? null;
  });
  // Very old records did not retain coverage. Recover the tag that was most
  // recently asked from its saved turn count rather than discarding the run.
  if (!tagCursors.some(cursorHasPages)) {
    const index = Math.max(0, campaign.pagesFetched - 1) % tagCursors.length;
    const queryKey = keys[index];
    const cursor = cappedCursor(campaign.pagesFetched * SEARCH_PAGE_SIZE);
    tagCursors[index] = cursor;
    if (queryKey) {
      const coverageIndex = coverage.findIndex(
        (entry) => entry.queryKey === queryKey,
      );
      const resumed = { queryKey, nextSkip: cursor, terminalReason: null };
      if (coverageIndex >= 0) coverage[coverageIndex] = resumed;
      else coverage.push(resumed);
    }
  }
  return {
    skip: campaign.skip,
    tagCursors,
    coverage,
  };
}

function pagesAvailableForContinuation(
  campaign: StoredCampaign,
  tagCursors: Array<number | null>,
  skip: number,
  pagesInRound: number,
): number {
  const tagged = (campaign.pickedTags ?? []).length > 0;
  const cursorPages: number = tagged
    ? tagCursors.reduce<number>(
        (total, cursor) =>
          total +
          (cursorHasPages(cursor)
            ? Math.ceil(
                (QUERY_PLACE_CEILING - (cursor ?? 0)) / SEARCH_PAGE_SIZE,
              )
            : 0),
        0,
      )
    : cursorHasPages(skip)
      ? Math.ceil((QUERY_PLACE_CEILING - skip) / SEARCH_PAGE_SIZE)
      : 0;
  return Math.max(0, Math.min(MAX_PAGES - pagesInRound, cursorPages));
}

/** Computes an in-place continuation without creating a second campaign. */
export function continuationFor(
  campaign: StoredCampaign,
  additionalTarget = 0,
): DiscoveryContinuation | null {
  if (
    campaign.status !== "complete" ||
    !Number.isInteger(additionalTarget) ||
    additionalTarget < 0 ||
    additionalTarget > MAX_FIND_MORE_COUNT
  ) {
    return null;
  }
  const remainingTarget =
    Math.max(0, campaign.target - campaign.count) + additionalTarget;
  if (remainingTarget === 0) return null;
  const isFalseRepeat = campaign.endReason === "provider_repeat";
  const cursors = isFalseRepeat
    ? continuationCursors(campaign)
    : {
        skip: campaign.skip,
        tagCursors: [...campaign.tagCursors],
        coverage: campaign.coverage,
      };
  // The areas searched so far have no more results. A campaign saved before
  // in-place areas were searched goes on to its city suburbs or province towns;
  // otherwise continuing means the owner's yes to nearby areas.
  const ranOut =
    campaign.exhausted &&
    (campaign.endReason === "provider_end" ||
      campaign.endReason === "provider_ceiling" ||
      campaign.endReason === "target_reached");
  const suburbs = ranOut ? suburbsLeft(campaign) : [];
  const nearbyAreas =
    ranOut && !suburbs.length ? nearbyAreasLeft(campaign) : [];
  const pagesAtProviderCeiling =
    nearbyAreas.length || suburbs.length
      ? Math.max(
          0,
          Math.min(
            MAX_PAGES -
              (additionalTarget > 0
                ? 0
                : (campaign.pagesInRound ?? campaign.pagesFetched)),
            QUERY_PLACE_CEILING / SEARCH_PAGE_SIZE,
          ),
        )
      : pagesAvailableForContinuation(
          campaign,
          cursors.tagCursors,
          cursors.skip,
          additionalTarget > 0
            ? 0
            : (campaign.pagesInRound ?? campaign.pagesFetched),
        );
  const estimatedPages = Math.min(
    pagesAtProviderCeiling,
    Math.max(1, Math.ceil(remainingTarget / SEARCH_PAGE_SIZE)),
  );
  const estimatedCostUsd = roundUsd(estimatedPages * PAGE_BUDGET_USD);
  const approvedRemainingUsd = Math.max(
    0,
    roundUsd(campaign.budgetUsd - campaign.spentUsd),
  );
  const minimumAdditionalBudgetUsd = roundUsd(
    Math.max(0, PAGE_BUDGET_USD - approvedRemainingUsd),
  );
  const recommendedAdditionalBudgetUsd = roundUsd(
    Math.max(
      minimumAdditionalBudgetUsd,
      estimatedCostUsd - approvedRemainingUsd,
    ),
  );
  const activeArea = inSearchArea(campaign).location;
  const lastSearchedArea =
    campaign.pageLog.at(-1)?.area ??
    (campaign.pageLog.length ? campaign.location : null);
  const queuedArea =
    !ranOut &&
    activeArea !== campaign.location &&
    activeArea !== lastSearchedArea
      ? [activeArea]
      : [];
  const continuingInArea =
    !ranOut && activeArea === lastSearchedArea ? activeArea : null;
  const nextAreas = [
    ...queuedArea,
    ...suburbsLeft(campaign),
    ...nearbyAreasLeft(campaign),
  ].filter((area, index, areas) => areas.indexOf(area) === index);
  const base = {
    campaignId: campaign.id,
    remainingTarget,
    pagesAtProviderCeiling,
    spentUsd: campaign.spentUsd,
    approvedBudgetUsd: campaign.budgetUsd,
    minimumAdditionalBudgetUsd,
    recommendedAdditionalBudgetUsd,
    estimatedPages,
    estimatedCostUsd,
    nextAreas: nextAreas.slice(0, 6),
    continuingInArea,
  };
  if (suburbs.length && pagesAtProviderCeiling > 0) {
    return { ...base, state: "ready", message: null, suburbs };
  }
  if (nearbyAreas.length && pagesAtProviderCeiling > 0) {
    return { ...base, state: "ready", message: null, nearbyAreas };
  }
  if (campaign.endReason === "provider_end") {
    return {
      ...base,
      state: "unavailable",
      message:
        "Maps returned no more results for this search or its nearby areas. Try another business type or area.",
    };
  }
  if (
    campaign.endReason === "provider_ceiling" ||
    pagesAtProviderCeiling === 0
  ) {
    return {
      ...base,
      state: "unavailable",
      message:
        "This search reached the 400 businesses Maps returns for one search. Try another business type or area.",
    };
  }
  if (
    campaign.endReason !== "provider_repeat" &&
    campaign.endReason !== "approved_budget" &&
    additionalTarget === 0
  ) {
    return null;
  }
  // The owner pays for new prospects only, so continuing towards the same
  // target never needs a new approval: `continueCurrent` extends the provider
  // page allowance by itself. The run still stops and asks before each
  // extension, and the page cap and provider ceiling above still end it.
  return { ...base, state: "ready", message: null };
}
