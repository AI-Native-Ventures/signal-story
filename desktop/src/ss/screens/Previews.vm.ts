/** The six columns of the Previews board, left to right. `change_asked` is on the board though the plan's list omits it. */
export type PreviewGroupKey =
  | "building"
  | "held_back"
  | "sent_not_opened"
  | "opened"
  | "change_asked"
  | "with_entrepreneur";

/** The colour pair of a row's badge: `danger` for a held back reason, `attention` for a deadline, `info` for a chat. */
export type PreviewBadgeTone = "danger" | "attention" | "info";

/**
 * One business with a preview. `sub` is the business type and place and `note` the line at the foot ("Started 09:14",
 * "Opened 3 times"): both are data, already written in Africa/Johannesburg time. `badge` is a short status beside the note
 * ("72 hours soon", "In chat", the reason a preview was held back).
 */
export type PreviewRowVm = {
  id: string;
  name: string;
  sub: string;
  note: string;
  badge?: { tone: PreviewBadgeTone; label: string };
};

/**
 * One column. `count` is every preview in it; `rows` are the ones drawn (a column can hold more than it draws, and the
 * board draws no "more" link). A group with a count of 0 is not drawn at all.
 */
export type PreviewGroupVm = {
  key: PreviewGroupKey;
  count: number;
  rows: PreviewRowVm[];
};

export type PreviewsVm = {
  /** The red count on the Needs a person link in the rail. */
  needsAPerson: number;
  /** The four tiles. `opened` and `paidAfterOpening` are percentages the server already formatted ("83%"). */
  stats: {
    built: number;
    opened: string;
    paidAfterOpening: string;
    heldBack: number;
  };
  groups: PreviewGroupVm[];
};
