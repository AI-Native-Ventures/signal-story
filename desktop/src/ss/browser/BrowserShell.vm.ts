// What every Browser page shares: the red count on the "Needs a person" link in the nav and the counts after "Now" and
// "Approvals" in the row of Browser pages. Each Browser screen's view model carries these two fields at its top level.

export type BrowserChromeVm = {
  /** The number on the nav's "Needs a person" link. */
  needsCount: number;
  /** The counts the Browser pages row draws. */
  tabs: { now: number; approvals: number };
};
