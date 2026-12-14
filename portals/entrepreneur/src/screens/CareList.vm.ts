import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * My clients, the "I look after" tab (entrepreneur/CareList), from GET /api/ss/team/care: the clients she looks after,
 * the days she covers for someone else, how many more she can take and how fast she answers. Money is whole cents;
 * the cover figures are the server's (per day rounded half up, the total the sum of those days), never divided here.
 */
export type CareRowVm = {
  id: string;
  name: string;
  /** The oldest question the owner asked that nobody has answered, and how many are waiting. `null` when none. */
  waiting: { text: string; hoursAgo: number; count: number } | null;
  /** Set when she covers this client for someone away. */
  cover: {
    /** The first name of the person she covers for. */
    forName: string;
    /** The plain day the cover ends. */
    until: string;
    /** What one day of work for this client pays her, in whole cents (2667 for R26.67). */
    perDayCents: number;
    daysSoFar: number;
    soFarCents: number;
  } | null;
};

export type CareListVm = {
  frame: TeamFrameVm;
  counts: { earnFrom: number; lookAfter: number };
  rows: CareRowVm[];
  /** What a client she looks after earns her a month. `null` when she has none of her own. */
  earns: { name: string; monthlyCents: number } | null;
  /** How many more clients she can look after. */
  room: number;
  /** The promise to the owner: a question is answered within this many working hours. */
  answerWithinHours: number;
};
