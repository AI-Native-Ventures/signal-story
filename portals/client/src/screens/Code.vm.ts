/** The Enter your code screen's view model. */
export type CodeVm = {
  /** Where the back arrow goes (Sign in, to change the number). */
  backHref: string;
  /** The number the code went to, as shown, for example "082 555 0142". */
  phone: string;
  /** The digits typed so far (0 to 6). Starts the boxes; a new value replaces what was typed. */
  code: string;
  /**
   * Seconds until a new code may be asked for. 0 means now. The server sets it after every send (30) and when it
   * answers 429 (its Retry-After); the screen counts it down and enables "Send a new code" at 0. A new value restarts it.
   */
  retryAfterSeconds: number;
  /**
   * Incremented by the caller on every send (and on every 429 answer). A resend can return the same
   * `retryAfterSeconds` as the send before it (30 again), so the countdown restarts on this stamp moving, not only
   * on the seconds changing. Leave it out and only a changed number of seconds restarts the countdown.
   */
  resendStamp?: number;
  /** Set when the last code was refused: `wrong` (try again) or `burned` (five wrong tries, a new code is needed). */
  problem?: "wrong" | "burned";
};
