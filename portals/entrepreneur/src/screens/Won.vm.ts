/**
 * entrepreneur/Won (`/calls/{id}/result/won`): the owner paid, and what that is worth. Shown once the payment is in, so the
 * month so far already includes this client. Money is whole cents.
 */
export type WonVm = {
  /** The business that paid. */
  business: string;
  /** What this client earns the entrepreneur each month for as long as she stays, in whole cents (5000 is R50). */
  earnCents: number;
  /** What the entrepreneur has earned this month so far, this client included, in whole cents (105000 is R1,050). */
  monthSoFarCents: number;
  /** The time now, ISO with the +02:00 offset. It names the month ("December") in Johannesburg. */
  now: string;
  /** Where "See my earnings" goes. */
  earningsHref: string;
  /** Where "Back to my calls" goes. */
  callsHref: string;
};
