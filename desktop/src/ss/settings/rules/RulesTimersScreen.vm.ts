// The Rules and timers screen's view model (admin/SettingsRules). Times are "HH:MM" in Africa/Johannesburg.

/** Quiet owners: settings outreach.ignored_hours and calls.max_tries. */
export type QuietValues = { quietHours: number; callTries: number };

/** A failed payment: the days after day 0 at which each step happens. */
export type PaymentFailsValues = {
  retryDays: number;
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

/**
 * What one Save press changed, in one object: for each section with an edit, only the fields the person edited, with
 * parsed values. "When a payment fails" and "Posts we put up for clients" are not here: Phase 4 owns them (P4-T17) and
 * the screen draws them as the board shows them, with nothing to edit.
 */
export type RulesPatch = {
  quiet?: Partial<QuietValues>;
  sending?: Partial<SendingValues>;
  freePreviews?: Partial<FreePreviewsValues>;
};
