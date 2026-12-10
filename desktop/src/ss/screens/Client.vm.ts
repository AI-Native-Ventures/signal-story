import type { BroughtInVm, PaymentVm } from "./keeping.ts";

// The view model of one client (admin/Client): the header, four figures, the website, the posts and requests of the week,
// the contact, plan and history cards. Money is whole cents and is null when the admin may not see revenue: the screen then
// leaves that figure empty. Every date and day word is written by the server (Africa/Johannesburg); the screen reads no clock.

/** Where a post stands. */
export type ClientPostStatus = "posted" | "clientOk" | "waitingOk";

/** Where a request stands for the client's page. */
export type ClientRequestState =
  | "done"
  | "usedInPosts"
  | "successAnswered"
  | "beingDone"
  | "needsYou";

export type ClientPostVm = {
  id: string;
  /** "Full valet special". */
  title: string;
  /** The line under it: "R180 this week only". */
  detail: string;
  /** "Monday 10:00". */
  goesOut: string;
  status: ClientPostStatus;
};

export type ClientRequestVm = {
  id: string;
  /** "3 Dec", "Today". */
  asked: string;
  request: string;
  state: ClientRequestState;
};

export type ClientPlanLineVm = {
  id: string;
  /** The plan or add-on name from the catalogue: "Website and 3 posts a week", "We post for you". */
  label: string;
  /** What it costs a month, whole cents; null when the admin may not see money. */
  cents: number | null;
};

export type ClientHistoryVm = {
  id: string;
  /** "Today", "25 Nov". */
  when: string;
  /** What happened, as a sentence ("Paid R1,000."). Money in it is left out by the server for an admin who may not see it. */
  text: string;
};

export type ClientVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  id: string;
  name: string;
  payment: PaymentVm;
  /** "Car wash" and "Katlehong": the line under the name reads "Car wash, Katlehong. Client since November." */
  trade: string;
  area: string;
  /** "November". */
  since: string;
  tiles: {
    /** Whole cents; null when the admin may not see money. */
    paysCents: number | null;
    paidSoFarCents: number | null;
    postsMade: number;
    openRequests: number;
  };
  website: {
    /** "sbu.signalstory.co.za". */
    liveAt: string;
    /** The client's own address, when they have one. */
    ownAddress: string | null;
    /** "3 December, new prices", when the site has been changed. */
    lastChange: string | null;
  };
  /** The posts of this week, or null when the client does not have We post for you (the card is then not drawn). */
  posts: ClientPostVm[] | null;
  requests: ClientRequestVm[];
  contact: {
    owner: string;
    /** "083 555 0178". */
    whatsapp: string;
    broughtIn: BroughtInVm;
    /** What the client pays a month at joining, whole cents; null when the admin may not see money. */
    joinedCents: number | null;
    /** What the person who brought them in earns: whole cents a month and the percent. None when nobody earns. */
    earns: { cents: number | null; percent: number } | null;
    /** Who looks after the client: an agent's name. */
    lookedAfterBy: string;
  };
  plan: {
    lines: ClientPlanLineVm[];
    /** "25 December". */
    nextPayment: string;
    /** "Debit order". */
    payingWith: string;
  };
  /** Newest first as the server sends them; drawn in the order given. */
  history: ClientHistoryVm[];
};
