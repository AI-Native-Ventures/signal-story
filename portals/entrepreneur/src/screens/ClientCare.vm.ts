import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * A client she looks after (entrepreneur/ClientCare), from GET /api/ss/team/clients/{businessId}.
 *
 * This view model has no phone number, not even in a text: an owner's number is returned only by the dial call the
 * "Call her" button makes (it writes number.revealed to the activity log), and is never drawn. The board shows the
 * number in the grey line under the name; that line is drawn without it until the board is corrected.
 */
export type ClientCareVm = {
  frame: TeamFrameVm;
  id: string;
  name: string;
  /** What the business does ("Beauty salon") and where ("Soweto"). */
  trade: string;
  area: string;
  /** The owner's first name, as she is called on the page. */
  ownerFirstName: string;
  /** What the owner last asked and has not been answered, or `null`. */
  question: { text: string; hoursAgo: number } | null;
  /** The plan, the support add-on, the last payment and the website, as the server read them. */
  planCents: number;
  supportCents: number | null;
  lastPayment: { on: string; state: "paid" } | null;
  website: "live" | "building" | "down";
  /** The day of her last note on this client, or `null` when she has none. */
  lastNoteOn: string | null;
};
