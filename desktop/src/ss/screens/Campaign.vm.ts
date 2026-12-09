/** Which part of the campaign page is open. */
export type CampaignTab = "prospects" | "search" | "conversation";

/** Which slice of the prospect list is shown. */
export type CampaignFilter = "all" | "strong" | "accepted" | "pending";

/** How well a prospect fits. The server decides it; the screen only draws it and never works it out from the number. */
export type CampaignBand = "strong" | "possible";

/** What the business has online, when we know. */
export type CampaignWebsite = "none" | "facebook" | "old" | "good";

export type CampaignProspectStatus = "accepted" | "pending";

export type CampaignProspect = {
  id: string;
  name: string;
  /** What the business does ("Furniture upholstery"). Data, shown as it is. May be empty. */
  tags: string[];
  /** Left out when we have not looked yet. */
  website?: CampaignWebsite;
  location: string;
  /** 0 to 100. */
  fit: number;
  band: CampaignBand;
  status: CampaignProspectStatus;
};

export type CampaignState = "finding" | "paused" | "complete" | "cancelled";

/** The campaign page of Lead discovery: one search, its budget and the prospects it found. */
export type CampaignVm = {
  /** The number on "Needs a person" in the admin nav. */
  needsCount: number;
  title: string;
  state: CampaignState;
  found: number;
  goal: number;
  /** Rand, whole numbers. */
  budget: { spent: number; cap: number };
  /** The tags the search was started with. */
  searchTags: string[];
  tab: CampaignTab;
  filter: CampaignFilter;
  filterCounts: Record<CampaignFilter, number>;
  query: string;
  /** The ids ticked when the page opens. */
  selectedIds: string[];
  rows: CampaignProspect[];
  /** Positions on this page, for "1 to 7 of 412". */
  page: { from: number; to: number; total: number };
  /** Tags the admin could add to widen the search. */
  widenTags: string[];
};
