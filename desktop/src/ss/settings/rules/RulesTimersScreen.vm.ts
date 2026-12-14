// The Rules and timers screen's view model (admin/SettingsRules). Times are "HH:MM" in Africa/Johannesburg.

/** Quiet owners: settings outreach.ignored_hours and calls.max_tries. */
export type QuietValues = { quietHours: number; callTries: number };

/**
 * A failed payment: the days after day 0 at which each step happens. `retryDays` is the setting billing.retry_days: the
 * server sends the list of days ([1, 3, 7]); the board draws one number (3), and a single number is read as a list of one.
 */
export type PaymentFailsValues = {
  retryDays: number | number[];
  callDays: number;
  pauseDays: number;
  downDays: number;
};

export type PostsValues = {
  postOnTheDay: boolean;
  clientsCanApproveFirst: boolean;
};

export type SendingValues = {
  newChatsPerDay: number;
  /**
   * The sending numbers allow different numbers of new chats a day, so `newChatsPerDay` (the lowest cap) is not one
   * saved value for every number. The wired route sets it only when the relay holds differing caps. Saving writes the
   * shown value to every number.
   */
  capsDiffer?: boolean;
  from: string;
  to: string;
};

export type ConfirmMode = "both" | "whatsapp";

export type FreePreviewsValues = {
  confirm: ConfirmMode;
  perContact: number;
  codeMinutes: number;
  wrongTries: number;
  perDevicePerDay: number;
  realEmailsOnly: boolean;
};

export type RulesTimersVm = {
  /** The unsaved bar shows on first paint (the board draws it). The first edit, Undo or Save hands over to the sections. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  quiet: QuietValues;
  paymentFails: PaymentFailsValues;
  posts: PostsValues;
  sending: SendingValues;
  freePreviews: FreePreviewsValues;
};

/** What a Save changed in "When a payment fails": the retry days as a list, the other steps as day counts. */
export type PaymentFailsPatch = {
  retryDays?: number[];
  callDays?: number;
  pauseDays?: number;
  downDays?: number;
};

/**
 * What one Save press changed, in one object: for each section with an edit, only the fields the person edited, with
 * parsed values.
 */
export type RulesPatch = {
  quiet?: Partial<QuietValues>;
  paymentFails?: PaymentFailsPatch;
  posts?: Partial<PostsValues>;
  sending?: Partial<SendingValues>;
  freePreviews?: Partial<FreePreviewsValues>;
};
