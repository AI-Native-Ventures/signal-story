import type { StoredCampaign } from "./discoveryCampaignStore";
import type {
  DiscoveryCoverage,
  DiscoveryQueryEndReason,
} from "./discoveryProvider";
import { QUERY_PLACE_CEILING } from "./discoverySearch";

export const MAX_COVERAGE_STREAMS = 256;

/**
 * Page boundaries this device has durably saved for each exact provider query
 * (business type, tag and area), so a later search does not buy the same pages
 * again.
 */
function coverageCursor(
  coverage: readonly DiscoveryCoverage[],
  queryKey: string,
): number {
  return coverage.find((entry) => entry.queryKey === queryKey)?.nextSkip ?? 0;
}

function coverageTerminalReason(
  coverage: readonly DiscoveryCoverage[],
  queryKey: string,
): DiscoveryQueryEndReason | null {
  return (
    coverage.find((entry) => entry.queryKey === queryKey)?.terminalReason ??
    null
  );
}

/** The coverage list with one query moved forward to `nextSkip`. */
export function advanceCoverage(
  coverage: readonly DiscoveryCoverage[],
  queryKey: string,
  nextSkip: number,
  terminalReason: DiscoveryQueryEndReason | null,
): DiscoveryCoverage[] {
  const previous = coverage.find((entry) => entry.queryKey === queryKey);
  const updated = {
    queryKey,
    nextSkip: Math.max(previous?.nextSkip ?? 0, nextSkip),
    terminalReason: terminalReason ?? previous?.terminalReason ?? null,
  };
  return [
    ...coverage
      .filter((entry) => entry.queryKey !== queryKey)
      .map((entry) => ({ ...entry })),
    updated,
  ].slice(-MAX_COVERAGE_STREAMS);
}

/**
 * How far a query was covered by any campaign whose coverage can be trusted,
 * and why it ended if it did.
 */
export function coveredQueryIn(
  campaigns: readonly Pick<StoredCampaign, "trustedCoverage" | "coverage">[],
  queryKey: string,
): DiscoveryCoverage {
  const coverage = campaigns
    .filter((campaign) => campaign.trustedCoverage)
    .map((campaign) => campaign.coverage)
    .reduce<DiscoveryCoverage>(
      (current, entries) => {
        const nextSkip = Math.max(
          current.nextSkip,
          coverageCursor(entries, queryKey),
        );
        return {
          queryKey,
          nextSkip,
          terminalReason:
            current.terminalReason ?? coverageTerminalReason(entries, queryKey),
        };
      },
      { queryKey, nextSkip: 0, terminalReason: null },
    );
  return {
    ...coverage,
    nextSkip: Math.min(QUERY_PLACE_CEILING, coverage.nextSkip),
  };
}
