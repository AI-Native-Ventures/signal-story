// The view model of the Entrepreneurs People page (admin/Entrepreneurs): figures, the people with their filter chips and
// sort, the call queue and the payout card. Plain data. Money is whole cents. `money` is the owner's numbers: it is null for
// someone who runs the day (Run the day), and then no money key exists anywhere in the model, so none can reach the page.

/** The chips, in the order the board draws them. */
export type PeopleFilter = "everyone" | "active" | "joining" | "paused";
export const PEOPLE_FILTERS: readonly PeopleFilter[] = [
  "everyone",
  "active",
  "joining",
  "paused",
];

/** What the list can be put in order by. The board draws "clients"; the menu is the wiring task's. */
export type PeopleSort =
  | "clients"
  | "callsWaiting"
  | "closedThisMonth"
  | "earns"
  | "name";
export const PEOPLE_SORTS: readonly PeopleSort[] = [
  "clients",
  "callsWaiting",
  "closedThisMonth",
  "earns",
  "name",
];

export type PersonStatus = "active" | "joining" | "paused";

export type PersonRow = {
  id: string;
  /** "Thabo M." */
  name: string;
  /** "Tembisa" */
  area: string;
  status: PersonStatus;
  /** The badge beside the name: "Active", "Agreement not signed". A joining person says what is missing. */
  statusText: string;
  /** Calls waiting for this person, or null when none can be given yet (not signed). */
  waiting: number | null;
  /** The most calls this person can hold; the bar under "Calls waiting" is `waiting` of this. */
  waitingMax: number;
  /** The bar is orange when the person is getting full, dark otherwise. */
  waitingBusy: boolean;
  callsThisWeek: number;
  closedThisMonth: number;
  /** "1 in 4": one close in this many calls, or null before there is one. */
  closesOneIn: number | null;
  clients: number;
  supports: number;
  /** "10 min ago", "Yesterday", "Invited 5 Dec". Worded by the server. */
  lastActive: string;
  /** Absent for someone who runs the day. */
  money?: { bringsInCents: number; earnsCents: number };
};

export type EntrepreneursVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  /** The month on screen, "2026-12". */
  month: string;
  tiles: {
    /** "3", and "1 more joining" under it. */
    active: number;
    joining: number;
    callsWaiting: number;
    /** "1 day". Worded by the server. */
    oldestWaiting: string;
    /** Calls that close: "1 in 5", and "Up from 1 in 6" when last month's is given. */
    closesOneIn: number;
    previousClosesOneIn: number | null;
  };
  filter: PeopleFilter;
  sort: PeopleSort;
  people: PersonRow[];
  queue: {
    offerIgnored: number;
    previewUnopened: number;
    askedForPerson: number;
    notGivenYet: number;
    calledNoAnswer: number;
    commissionQueries: number;
  };
  money: EntrepreneursMoney | null;
};

export type EntrepreneursMoney = {
  /** Clients they closed, and how many percent of all clients that is. */
  closed: { count: number; percentOfClients: number };
  /** What the clients they won pay in a month. */
  bringsInCents: number;
  payout: {
    /** The day it is paid, "2026-12-31". */
    payDate: string;
    owedCents: number;
    commissionCents: number;
    supportCents: number;
    supportClients: number;
    lines: { id: string; name: string; cents: number }[];
  };
};

/** The people a chip shows. "everyone" is all of them. */
export function peopleIn(
  people: readonly PersonRow[],
  filter: PeopleFilter,
): PersonRow[] {
  return filter === "everyone"
    ? [...people]
    : people.filter((p) => p.status === filter);
}

/** How many people each chip holds, counted from the people themselves. */
export function filterCounts(
  people: readonly PersonRow[],
): Record<PeopleFilter, number> {
  return {
    everyone: people.length,
    active: peopleIn(people, "active").length,
    joining: peopleIn(people, "joining").length,
    paused: peopleIn(people, "paused").length,
  };
}

function sortValue(p: PersonRow, sort: PeopleSort): number {
  switch (sort) {
    case "clients":
      return p.clients;
    case "callsWaiting":
      return p.waiting ?? -1;
    case "closedThisMonth":
      return p.closedThisMonth;
    case "earns":
      return p.money?.earnsCents ?? -1;
    case "name":
      return 0;
  }
}

/** The people in the order asked for: largest first, a tie by name; "name" is A to Z. A new array, the input is unchanged. */
export function sortPeople(
  people: readonly PersonRow[],
  sort: PeopleSort,
): PersonRow[] {
  return [...people].sort((a, b) => {
    const byName = a.name.localeCompare(b.name);
    if (sort === "name") return byName;
    return sortValue(b, sort) - sortValue(a, sort) || byName;
  });
}

/** The rows on screen: the chip's people, in order. */
export function visiblePeople(
  people: readonly PersonRow[],
  filter: PeopleFilter,
  sort: PeopleSort,
): PersonRow[] {
  return sortPeople(peopleIn(people, filter), sort);
}

/** The words under "Calls that close" when last month's figure is known, or null. */
export function closeTrend(
  oneIn: number,
  previous: number | null,
): { direction: "up" | "down"; previous: number } | null {
  if (previous === null || previous === oneIn) return null;
  // One in 5 closes more calls than one in 6.
  return { direction: previous > oneIn ? "up" : "down", previous };
}
