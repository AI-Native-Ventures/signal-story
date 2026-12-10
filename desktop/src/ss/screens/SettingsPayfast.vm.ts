/** How the PayFast connection is doing, as the library's status badge names it. */
export type PayfastConnection =
  | "connected"
  | "not-connected"
  | "checking"
  | "needs-attention";

/**
 * What to do when a payment fails. Phase 4 owns the behaviour and the settings keys; until then the screen shows the stored
 * values and takes no edit.
 */
export type PaymentFailureRules = {
  /** Days after the failure to try the card again: 1, 3, 7. */
  retryAfterDays: number[];
  pauseWebsiteAfterDays: number;
  takeWebsiteDownAfterDays: number;
  /** Tell the client on WhatsApp each time. */
  tellClient: boolean;
};

/** The Settings, Payment provider screen's view model. */
export type SettingsPayfastVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  connection: PayfastConnection;
  /** The end of the merchant ID, shown as "ID ending 2291". The full ID is never sent to the screen. */
  merchantLast4: string;
  /** `payfast.card_enabled`. */
  cardEnabled: boolean;
  /** `payfast.debit_order_enabled`. */
  debitOrderEnabled: boolean;
  /** How long until money reaches the bank, in the setting's own words (a placeholder until it is known). */
  payoutTiming: string;
  /** Seconds since PayFast's latest message (the newest ITN), or null when there has been none. Live: never an edit. */
  lastMessageAgoSeconds: number | null;
  paymentFailure: PaymentFailureRules;
};

/** What changed, by setting key: `{ "payfast.debit_order_enabled": false }`. Each pair is one `PUT /api/ss/settings/{key}`. */
export type SettingsPayfastPatch = Partial<{
  "payfast.card_enabled": boolean;
  "payfast.debit_order_enabled": boolean;
}>;
