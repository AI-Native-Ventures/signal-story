export type CampaignStatus = "finding" | "paused" | "complete";
export type CampaignFilter = "all" | CampaignStatus;

/** One discovery campaign as a card. `dateLabel` is the day shown after Started, Paused or Finished (Africa/Johannesburg). */
export type CampaignCardVm = {
  id: string;
  name: string;
  place: string;
  status: CampaignStatus;
  found: number;
  target: number;
  offersSent: number;
  saidBuildIt: number;
  paying: number;
  dateLabel: string;
};

/** The All campaigns screen: every campaign, and which status tab is on. */
export type CampaignsVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  filter: CampaignFilter;
  campaigns: CampaignCardVm[];
};

export const FILTERS: readonly CampaignFilter[] = [
  "all",
  "finding",
  "paused",
  "complete",
];

/** How many campaigns each tab holds. One pass over the list. */
export function statusCounts(
  campaigns: readonly CampaignCardVm[],
): Record<CampaignFilter, number> {
  const counts: Record<CampaignFilter, number> = {
    all: campaigns.length,
    finding: 0,
    paused: 0,
    complete: 0,
  };
  for (const campaign of campaigns) counts[campaign.status] += 1;
  return counts;
}

/** The campaigns a tab shows. */
export function filterCampaigns(
  campaigns: readonly CampaignCardVm[],
  filter: CampaignFilter,
): CampaignCardVm[] {
  return filter === "all"
    ? [...campaigns]
    : campaigns.filter((campaign) => campaign.status === filter);
}
