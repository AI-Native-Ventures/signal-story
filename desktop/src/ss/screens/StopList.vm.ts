/**
 * The Stop list screen's view model (admin/StopList): the numbers we will not message again.
 *
 * A stop list row never carries a full phone number. The server sends the last four digits and nothing else, so no
 * screen, log or test fixture can show one. `StopList.types.test.ts` fails the type check if a field is added that
 * could hold the number.
 */
export type StopRowVm = {
  id: string;
  business: string;
  /** The last 4 digits of the number, as text ("0144"). The screen draws "Ending 0144". */
  endingDigits: string;
  /** What they said, as written for the screen ("Stop", "Not interested, told Thabo M."). */
  said: string;
  /** When, ready to show in Johannesburg time ("Monday", "4 Dec"). */
  when: string;
  campaign: string;
};

export type StopListVm = {
  /** Numbers on the list. */
  onList: number;
  addedThisWeek: number;
  /** Messages the list is holding back right now. */
  heldBack: number;
  /**
   * Whether this admin may export the list (the export file holds full numbers). The Export button shows only when
   * true. The server still refuses an export to anyone without the right.
   */
  canExport: boolean;
  rows: StopRowVm[];
  /** The rows shown: "1 to 4 of 37". */
  page: { from: number; to: number; total: number };
};
