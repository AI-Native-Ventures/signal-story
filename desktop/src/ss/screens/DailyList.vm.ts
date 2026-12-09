/**
 * The Tomorrow's list screen's view model (admin/Batch): the businesses that get the first offer tomorrow, and what
 * they get. Plain data, ready to show. The admin approves the list by its count, so a list that changed after they
 * looked is refused by the server (`onApprove` hands back the count the admin saw).
 */
export type DailyListSort = "best_fit";

/** The Meta approval state of the message template. Only "Approved" lets the list go. */
export type TemplateStatus = "Approved" | "Pending" | "Rejected";

export type DailyListRowVm = {
  /** The business id, handed to `onRemove`. */
  id: string;
  name: string;
  /** The kind of business ("Upholstery"). */
  kind: string;
  area: string;
  /** The fit score, 0 to 100. */
  score: number;
  /** Strong fit draws the accent bar, possible fit the grey one. */
  fit: "strong" | "possible";
  /** The one-line reason the business is on the list ("No website"). */
  why: string;
};

export type DailyListVm = {
  /** How many businesses are on tomorrow's list. This is the number on the Approve button and what `onApprove` hands back. */
  count: number;
  /** When the first message goes, in Johannesburg time ("08:00"). */
  startsAt: string;
  /** The gap between messages, in minutes. */
  paceMinutes: { from: number; to: number };
  /** The sending number: its place in the pool and the name it shows. */
  from: { number: number; name: string };
  /** The cost of the list in rand. */
  costRand: number;
  template: {
    name: string;
    status: TemplateStatus;
    /** The message as the owner reads it, with [Owner] and [Business] left in. */
    preview: string;
  };
  /** Every number on the list was checked against the stop list. */
  checkedAgainstStopList: boolean;
  rows: DailyListRowVm[];
  /** The rows shown: "1 to 6 of 30". */
  page: { from: number; to: number; total: number };
  sort: DailyListSort;
};
