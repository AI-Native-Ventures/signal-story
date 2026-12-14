import type { TeamFrameVm } from "./TeamFrame.tsx";

export { formatRand } from "./formatRand.ts";

/**
 * My clients, the "I earn from" tab (entrepreneur/Clients, and ClientsEmpty when `counts.earnFrom` is 0).
 * The numbers are the server's: counts and this month's amounts come straight from GET /api/ss/team/clients
 * (the earnings engine), nothing is added up or divided here.
 */
export type ClientNoteKind =
  /** She brought the business in and looks after it: all three steps, plus the support. */
  | "brought_in_care"
  /** She brought the business in. */
  | "brought_in"
  /** She got the yes to a preview and the payment. */
  | "yes_and_payment"
  | "yes"
  | "payment"
  /** The business stopped paying for now. It earns her nothing. */
  | "paused";

export type ClientNote = {
  kind: ClientNoteKind;
  /** The share she earns on this client, as a whole percent (30, 20, 10). Not used by `paused`. */
  percent: number;
};

export type ClientRowVm =
  | {
      kind: "client";
      id: string;
      name: string;
      note: ClientNote;
      /** What this client earns her this month, in whole cents. */
      amountCents: number;
      /** The row opens the client page. A client with nothing to show yet is plain text. */
      canOpen: boolean;
    }
  | {
      /** The clients past the first few, grouped into one row with the same share. */
      kind: "more";
      id: string;
      count: number;
      note: ClientNote;
      amountCents: number;
    };

export type ClientsVm = {
  frame: TeamFrameVm;
  counts: {
    /** "I earn from 10". */
    earnFrom: number;
    /** "I look after 2". */
    lookAfter: number;
  };
  rows: ClientRowVm[];
};
