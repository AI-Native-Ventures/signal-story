/**
 * How a post goes out:
 * - "on_the_day": it goes out on its day unless the owner taps Fix this first.
 * - "wait_for_ok": nothing goes out until the owner taps Looks good.
 */
export type PostingMode = "on_the_day" | "wait_for_ok";

/** client/PostSettings: the two ways we can post for the owner. */
export type PostSettingsVm = {
  /** The business name, the grey name in the top bar. */
  business: string;
  /** The mode the owner has saved now. The screen follows it: a new value here changes the chosen card. */
  mode: PostingMode;
  /** True while a save is on its way: the Save button shows its busy look and ignores taps. */
  saving: boolean;
  /** Where the back arrow goes (Check your posts). */
  backHref: string;
};
