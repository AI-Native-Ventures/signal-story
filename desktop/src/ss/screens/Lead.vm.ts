/** One line of the lead's history. `at` is an ISO instant; the screen shows the day in Johannesburg time. */
export type LeadTimelineEntry = {
  at: string;
  text: string;
};

/**
 * The One lead screen's view model (admin/Lead). Every text a person reads that is data (names, labels the server
 * already worded, numbers) is a string here; the words around them come from the i18n catalogue.
 *
 * `with` and `commission` are filled by Phase 5 (the entrepreneur who holds the lead and what she earns): while they
 * are absent the "With ..." badge, the Opportunity "With" row and the commission row are not drawn.
 */
export type LeadVm = {
  /** The lead's id. The screen starts afresh (no draft note, no open confirm) when it changes. */
  id: string;
  name: string;
  /** The clock for "Today": an ISO instant. The screen never reads the system clock. */
  now: string;
  /** The red counts on the nav rail. */
  navCounts?: { needs?: number };
  /** The stage as the owner of the page reads it ("Preview sent"). */
  stage: string;
  /** The entrepreneur who holds this lead ("Lerato K."). Absent until Phase 5. */
  with?: string;
  /** What she earns if the owner pays ("10%, R50 a month"). Absent until Phase 5. */
  commission?: string;
  fit: {
    /** 0 to 100. */
    score: number;
    /** "Strong fit". */
    label: string;
    /** The chips under the title. */
    tags: string[];
    onlineToday: string;
    rating: string;
    preview: string;
  };
  /** In any order: the screen puts the newest first. */
  timeline: LeadTimelineEntry[];
  whatsapp: {
    /** The badge ("Replied"). */
    status: string;
    number: string;
    firstMessage: string;
    replyWindow: string;
  };
  plan: string;
  nextStep: string;
  contact: {
    owner: string;
    /** Null: the business has none ("None"). */
    website: string | null;
    address: string;
  };
  source: {
    foundOn: string;
    campaign: string;
    /** An ISO instant, shown as a day ("2 December"). */
    foundAt: string;
  };
  /** The reasons the "Mark as lost" confirm offers. */
  lostReasons: string[];
};
