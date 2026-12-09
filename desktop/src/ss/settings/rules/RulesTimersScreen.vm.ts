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

/** What one section changed: only the fields the person edited, with parsed values. One section per patch. */
export type RulesPatch = {
  quiet?: Partial<QuietValues>;
  paymentFails?: Partial<PaymentFailsValues>;
  posts?: Partial<PostsValues>;
  sending?: Partial<SendingValues>;
  freePreviews?: Partial<FreePreviewsValues>;
};
