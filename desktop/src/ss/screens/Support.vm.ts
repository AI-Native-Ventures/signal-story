// The view model of the Entrepreneurs Support page (admin/Support): who looks after which client, and who has room to take more.
// Plain data. Money is whole cents. `money` is the owner's numbers: it is null for someone who runs the day (Run the day), and
// then no money key exists in the model.

export type SupportRow = {
  id: string;
  /** The client's business. */
  client: string;
  /** The entrepreneur who looks after the client. */
  supporterId: string;
  supporter: string;
  /** The day the support started, "2026-12-05". */
  since: string;
  /** Questions the client asked that are not answered yet. */
  openQuestions: number;
  /** How fast this person answers: the words ("3 hours", "40 min") and whether that is slow. Worded by the server. */
  answersIn: { text: string; slow: boolean };
};

/** One entrepreneur's room: how many clients they look after, of the most they can. */
export type RoomRow = {
  id: string;
  name: string;
  taking: number;
  max: number;
};

export type SupportVm = {
  needsCount: number;
  tiles: {
    /** Clients paying for a person to look after them. */
    payingClients: number;
    openQuestions: number;
    /** "3 hours". Worded by the server. */
    slowestAnswer: string;
  };
  money: {
    /** What those clients pay a month, together. */
    paysCents: number;
    /** What is paid out to support people a month, and the rate for each client. */
    payoutCents: number;
    perClientCents: number;
  } | null;
  rows: SupportRow[];
  room: RoomRow[];
};

/** Whether a person can take one more client. */
export function hasRoom(person: RoomRow): boolean {
  return person.taking < person.max;
}

/** The people a client could move to: everyone with room except the person already looking after them. */
export function candidatesFor(
  room: readonly RoomRow[],
  supporterId: string,
): RoomRow[] {
  return room.filter((person) => person.id !== supporterId);
}
