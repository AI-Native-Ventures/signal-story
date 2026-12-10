import type { PageVm } from "./keeping.ts";

// The view model of the Requests list (admin/Requests): four figures, the filter chips with their counts, the page of requests
// and the pager. Ages are seconds counted by the server; the screen writes them with the shared age words.

/** The filter chips, in the order the board draws them. */
export type RequestsFilterId =
  | "all"
  | "changes"
  | "photos"
  | "brand"
  | "passedOn";

export const REQUESTS_FILTERS: readonly RequestsFilterId[] = [
  "all",
  "changes",
  "photos",
  "brand",
  "passedOn",
];

/** Where a request stands: waiting for an admin, with an agent or person, or answered. */
export type RequestState = "needsYou" | "beingDone" | "answered";

/** Where in the client's portal a request was made. */
export type RequestPortalPlace =
  | "talkToUs"
  | "photos"
  | "brand"
  | "askChange"
  | "addMore";

/** How a request came in: from the client's portal, or passed on by a person who talked with the client. */
export type RequestCameInVm =
  | { kind: "portal"; place: RequestPortalPlace }
  | { kind: "passedOn"; person: string; how: "inChat" | "afterCall" };

/** Who has it now: the admin looking at the list, or a named agent or person ("Designer", "Lerato K."). */
export type RequestWithVm = { kind: "you" } | { kind: "named"; name: string };

export type RequestRowVm = {
  id: string;
  /** Two letters in the square avatar. */
  initials: string;
  /** The client's business name. */
  business: string;
  /** What the client asks for, in their words. */
  asks: string;
  cameIn: RequestCameInVm;
  with: RequestWithVm;
  /** How long it has waited, in seconds. */
  ageSeconds: number;
  state: RequestState;
};

export type RequestsVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  tiles: {
    open: number;
    waitingForYou: number;
    /** Seconds the oldest waiting request has waited; null when none waits (the line under the figure is not drawn). */
    oldestWaitingSeconds: number | null;
    doneThisWeek: number;
    /** The usual time from asking to done, in seconds. */
    usualSeconds: number;
  };
  /** The chip that is on. */
  filter: RequestsFilterId;
  /** How many requests each chip holds. */
  counts: Record<RequestsFilterId, number>;
  /** The client chosen in the drop-down, or none for "All clients". */
  client?: string;
  rows: RequestRowVm[];
  page: PageVm;
};
