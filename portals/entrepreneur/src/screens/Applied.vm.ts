/**
 * "We have your application" (board entrepreneur/Applied): the page a person lands on after the voice note, and on
 * every sign-in until someone decides. It shows the six steps of joining, with this one marked done and the next one
 * current. The numbers are settings, shown as they are.
 */
export type AppliedVm = {
  /** When the person applied, as shown: "Today", or the day. */
  appliedOn: string;
  /** How long the answer takes, as shown, for example "2 days". Used in the line under the title and under step 2. */
  decideWithin: string;
  /** The minutes training takes, for example 15. */
  trainingMinutes: number;
  /** How many trial calls come before the full list, for example 5. */
  trialCalls: number;
};
