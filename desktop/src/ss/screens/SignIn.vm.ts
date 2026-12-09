/**
 * The Sign in screen's view model. `sent` is the "Check your email" card, `expired` the "This link has expired" card.
 * `resendInSeconds` is the countdown on the "Send again in 30s" box beside the sent card (absent: no box).
 */
export type SignInVm = {
  state: "idle" | "sending" | "sent" | "expired";
  email: string;
  error?: string;
  resendInSeconds?: number;
};
