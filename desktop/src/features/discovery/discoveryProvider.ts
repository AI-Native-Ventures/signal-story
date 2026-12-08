import * as React from "react";

import type { DiscoveryLocation } from "./discoveryLocation";
import { getRealDiscoveryProvider } from "./discoveryRuntime";
import type { CampaignQualificationSettings } from "./qualificationCampaign";

export type DiscoveryAudience = "businesses" | "people";
export type DiscoveryRunStatus =
  | "running"
  | "paused"
  | "cancelled"
  | "failed"
  | "complete";

export type DiscoveryRunner = {
  name: string;
  pubkey: string | null;
};

/** Why a completed run cannot keep asking this query for another page. */
export type DiscoveryEndReason =
  | "target_reached"
  | "provider_end"
  | "provider_ceiling"
  | "approved_budget"
  | "provider_repeat";

/** Reasons a particular provider query stream cannot usefully continue. */
export type DiscoveryQueryEndReason = Extract<
  DiscoveryEndReason,
  "provider_end" | "provider_ceiling" | "provider_repeat"
>;

/** What the relay returned and the campaign saved for one paid provider page. */
export type DiscoveryPageLog = {
  /** One-based page number within this campaign, including resumed pages. */
  page: number;
  /** The provider offset requested for this page. */
  skip: number;
  /** Normalized places the relay returned to the desktop for this page. */
  placesReturned: number;
  /** New prospects persisted from this page. */
  newProspectsSaved: number;
  /** Results skipped because the business was already in Leads. */
  alreadyInLeads: number;
  /** Provider place ids on this page already returned to this campaign. */
  repeatedInCampaign: number;
  /** Provider-estimated charge for the returned records. */
  costUsd: number;
  /** The evidence-backed reason this page ended the run, if it did. */
  stopReason: DiscoveryEndReason | null;
  /** The area this page searched. Pages saved before areas existed omit it. */
  area?: string;
  /** The plain word Maps was asked for. Pages saved before search words omit it. */
  word?: string;
};

/** What Find more can safely do without starting a separate campaign. */
export type DiscoveryContinuation = {
  campaignId: string;
  state: "ready" | "unavailable";
  /** Plain-language reason when a query genuinely cannot continue. */
  message: string | null;
  remainingTarget: number;
  pagesAtProviderCeiling: number;
  /** Provider-cost value retained for storage and continuation arithmetic. */
  spentUsd: number;
  /** Provider-cost value retained for storage and continuation arithmetic. */
  approvedBudgetUsd: number;
  /** Provider-cost value needed before another provider page can be requested. */
  minimumAdditionalBudgetUsd: number;
  /** Provider-cost value for the suggested remaining-target approval. */
  recommendedAdditionalBudgetUsd: number;
  /** Minimum pages needed for the remaining target before duplicate skips. */
  estimatedPages: number;
  /** Provider cost of those minimum pages. */
  estimatedCostUsd: number;
  /**
   * Set when continuing means searching nearby areas, because the areas
   * searched so far have no more results. Nearest first.
   */
  nearbyAreas?: string[];
  /** The first places the next approval round will try, inside then around the selection. */
  nextAreas?: string[];
  /** The last searched area will resume before moving to any unsearched place. */
  continuingInArea?: string | null;
  /**
   * Set when continuing means searching in-place areas: city suburbs or
   * province towns. These are inside the place the owner chose. Search order.
   */
  suburbs?: string[];
};

/**
 * A saved page boundary for a business type, its chosen tags and one exact
 * place. New campaigns use it to avoid paying for the same provider pages.
 */
export type DiscoveryCoverage = {
  queryKey: string;
  /** The first page offset that has not already been paid for and saved. */
  nextSkip: number;
  /** A terminal result on this device prevents another local campaign rebuying it. */
  terminalReason: DiscoveryQueryEndReason | null;
};

export type DiscoveryCampaign = {
  id: string;
  name: string;
  audience: DiscoveryAudience;
  industryId: string;
  industryName: string;
  verticalId: string;
  verticalName: string;
  /** Search refinements chosen from this type's generated tag layer. */
  pickedTags?: string[];
  location: string;
  /** A selected geocoder result. Legacy campaigns can omit it and still read. */
  locationSelection?: DiscoveryLocation | null;
  target: number;
  count: number;
  /** Provider-cost value retained in durable campaign storage. */
  budgetUsd: number;
  /** Actual provider estimate accumulated from pages that were fully saved. */
  spentUsd?: number;
  criteria: string;
  status: DiscoveryRunStatus;
  prospectIds: string[];
  created: boolean;
  /** Who started the run; the screens say "Run by <name>". */
  runBy?: DiscoveryRunner | null;
  /**
   * True only for the test-build stand-in runner. The screens then keep the
   * design's "Example" wording; a real run never claims to be simulated.
   */
  simulated?: boolean;
  /** Plain-words reason shown when `status` is "failed". */
  failureReason?: string | null;
  /** Whether the results were posted in the Sales channel. */
  postedInSales?: boolean;
  /** Unix seconds the campaign was approved. */
  createdAt?: number;
  /** Places the search found that were already in Leads, so not added again. */
  skippedDuplicates?: number;
  /**
   * Plain-words reason a finished run is below its target; null when the target
   * was reached. It states only the observed stopping evidence.
   */
  endNote?: string | null;
  /** Machine-readable companion to `endNote`, used by Find more. */
  endReason?: DiscoveryEndReason | null;
  /** Device-local page boundaries, one for each provider query stream. */
  coverage?: DiscoveryCoverage[];
  /** Per-page evidence from the relay response and the persisted outcomes. */
  runLog?: DiscoveryPageLog[];
  /** Pages saved so far, including pages from any in-place continuation. */
  pagesFetched?: number;
  /** Pages saved since the most recent explicit Find more approval. */
  pagesInRound?: number;
  /** Every area this campaign has searched, the chosen place first. */
  areasSearched?: string[];
  /** Nearby areas not searched yet, nearest first. Searched only after a yes. */
  nearbyAreasLeft?: string[];
  /** How many in-place areas this campaign searched. */
  suburbsSearched?: number;
  /** In-place areas not searched yet, in search order. */
  suburbsLeft?: string[];
  /** Device-local optional website-check settings. Legacy campaigns omit it. */
  qualification?: CampaignQualificationSettings;
};

export type DiscoveryCampaignInput = Omit<
  DiscoveryCampaign,
  "id" | "count" | "budgetUsd" | "status" | "prospectIds" | "created"
>;

export type DiscoveryCampaignProvider = {
  getCurrent: () => DiscoveryCampaign | null;
  getCampaigns: () => DiscoveryCampaign[];
  select: (campaignId: string) => Promise<void>;
  subscribe: (
    listener: (campaign: DiscoveryCampaign | null) => void,
  ) => () => void;
  /**
   * Starts a campaign. A supplied signal stops only work before the campaign
   * is persisted, so a timed-out group slot cannot create an orphan later.
   */
  start: (
    input: DiscoveryCampaignInput,
    signal?: AbortSignal,
  ) => Promise<DiscoveryCampaign>;
  /** Persists local qualification selection and the bounded run's state. */
  updateQualification?: (
    campaignId: string,
    settings: CampaignQualificationSettings,
  ) => Promise<DiscoveryCampaign>;
  /** Describes whether the current campaign can safely continue in place. */
  getContinuation: (additionalTarget?: number) => DiscoveryContinuation | null;
  /** Describes whether one named campaign can safely continue in place. */
  getContinuationFor: (
    campaignId: string,
    additionalTarget?: number,
  ) => DiscoveryContinuation | null;
  /** Continues the current campaign, optionally after a newly approved amount. */
  continueCampaign: (additionalBudgetUsd?: number) => Promise<void>;
  /** Continues one named campaign without changing which campaign is visible. */
  continueCampaignFor: (
    campaignId: string,
    additionalBudgetUsd?: number,
  ) => Promise<void>;
  /** Raises the target and starts one bounded, explicitly approved round. */
  findMoreFor: (campaignId: string, additionalTarget: number) => Promise<void>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  cancel: () => Promise<void>;
  retry: () => Promise<void>;
  /** Restarts one paused or failed campaign without changing the visible tab. */
  resumeCampaign: (campaignId: string) => Promise<void>;
  retryCampaign: (campaignId: string) => Promise<void>;
};

declare global {
  interface Window {
    __BUZZ_E2E_W10_DISCOVERY_PROVIDER__?: DiscoveryCampaignProvider;
    __BUZZ_E2E_W10_FAIL_NEXT_RUN__?: boolean;
    __BUZZ_E2E_W10_FAIL_NEXT_START__?: boolean;
    /** Number of transient start failures left for multi-city E2E coverage. */
    __BUZZ_E2E_W10_TRANSIENT_START_FAILURES__?: number;
    /** Makes the next initial city start fail for every unstarted city. */
    __BUZZ_E2E_W10_FAIL_NEXT_START_GLOBALLY__?: boolean;
  }
}

/**
 * The runner behind Find prospects. A test build may install a stand-in on
 * `window`; it always wins. Otherwise the real runner for the active community
 * (search through the relay, results saved as prospect records).
 */
export function getDiscoveryCampaignProvider(): DiscoveryCampaignProvider | null {
  if (typeof window === "undefined") return null;
  return (
    window.__BUZZ_E2E_W10_DISCOVERY_PROVIDER__ ?? getRealDiscoveryProvider()
  );
}

export function useDiscoveryCampaign() {
  const provider = getDiscoveryCampaignProvider();
  const [campaign, setCampaign] = React.useState<DiscoveryCampaign | null>(
    () => provider?.getCurrent() ?? null,
  );

  React.useEffect(() => {
    if (!provider) {
      setCampaign(null);
      return;
    }
    const unsubscribe = provider.subscribe(setCampaign);
    setCampaign(provider.getCurrent());
    return unsubscribe;
  }, [provider]);

  return { campaign, provider };
}
