/** Which industries the grid shows: every one, those that fit us now, or those for later. */
export type DiscoveryFilter = "all" | "fits_now" | "later";

/** A campaign to pick up again. `line` is the progress words ("412 of 500 found"); `found` and `target` draw the bar. */
export type DiscoveryResume = {
  id: string;
  name: string;
  /** Where it searches ("Soweto and Tembisa"). */
  place: string;
  state: "finding" | "paused";
  line: string;
  found: number;
  target: number;
};

/** One industry card. `id` is the taxonomy id (it also picks the card's picture). */
export type DiscoveryIndustry = {
  id: string;
  name: string;
  typeCount: number;
  fitsNow: boolean;
};

/** The Lead discovery home (admin/Leads) view model. */
export type DiscoveryHomeVm = {
  /** The red count on "Needs a person" in the rail (0 draws nothing). */
  needsCount: number;
  /** How many business types exist in all ("Search 51 industries and 869 business types"). */
  typeTotal: number;
  resume: DiscoveryResume[];
  /** The chip that is on when the screen opens. */
  filter: DiscoveryFilter;
  counts: { all: number; fitsNow: number; later: number };
  /** Every industry, in the order the grid draws them. The filter narrows what shows. */
  industries: DiscoveryIndustry[];
  /** The business types picked so far. */
  selected: { id: string; name: string }[];
};
