/** What the owner tapped when the app asked "was that call helpful?". `not_asked` is no tap yet (never a cross). */
export type OwnerVerdict =
  | "helpful"
  | "not_helpful"
  | "no_answer"
  | "not_asked";

/** One trial call, in the order she made them. */
export type TrialCallVm = {
  id: string;
  /** 1 to 5: the call's place in her trial. */
  number: number;
  business: string;
  /** What she recorded, in her words: "Wants a change first". */
  recorded: string;
  /** She recorded it within 10 minutes of the call. */
  recordedInTime: boolean;
  /** The owner opened the link she sent. */
  ownerOpenedLink: boolean;
  ownerSaid: OwnerVerdict;
};

/** Someone else on trial. `callsDone` is null while she is still in training. */
export type TrialQueueRowVm = {
  id: string;
  name: string;
  initials: string;
  place: string;
  callsDone: { done: number; total: number } | null;
  /** Calls waiting for the admin's word; 0 draws nothing. */
  waiting: number;
};

/** The Trial calls screen's view model: the trial being judged, the people also on trial. */
export type TrialReviewVm = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  entrepreneur: {
    id: string;
    name: string;
    /** "Ayanda": the word the note is addressed to. */
    firstName: string;
    initials: string;
    place: string;
    callsDone: number;
    callsTotal: number;
  };
  calls: TrialCallVm[];
  /** The note she sees in her app, as saved. */
  note: string;
  alsoOnTrial: TrialQueueRowVm[];
};
