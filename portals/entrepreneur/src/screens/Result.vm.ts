/** How a call ended: the five results the server takes (POST /api/ss/team/calls/{id}/result). */
export type ResultChoice =
  | "will_pay"
  | "wants_change"
  | "call_back"
  | "no_answer"
  | "not_interested";

/** The choices in the order the page draws them. */
export const RESULT_CHOICES: readonly ResultChoice[] = [
  "will_pay",
  "wants_change",
  "call_back",
  "no_answer",
  "not_interested",
];

/** A note on "She wants a change first" needs at least this many characters (after trimming). */
export const NOTE_MIN = 3;

/**
 * entrepreneur/Result (`/calls/{id}/result`): "How did it go?" The screen keeps what the person has picked and typed, and
 * starts from `selected` and `note`. When the call changes, or the server sends a different starting point, the form starts
 * over from it, so what is on screen is always about this call.
 */
export type ResultVm = {
  /** The call, for example "c-41". */
  callId: string;
  /** Where the back arrow goes (the brief). */
  backHref: string;
  /** The signed-in person's initials, for the account link in the top bar. */
  initials: string;
  /** Alerts nobody has opened. Above 0 the bell has the orange dot. */
  unread: number;
  /** The business that was called. */
  business: string;
  /** Which try this is (1) and how many there are (3): "No answer" says "Try 1 of 3". */
  triesUsed: number;
  triesOf: number;
  /** The choice the form starts on. Null: nothing picked yet and Save waits. */
  selected: ResultChoice | null;
  /** What the note field starts with (only "She wants a change first" has one). */
  note: string;
};

/** What the page posts: POST /api/ss/team/calls/{callId}/result. The note is only sent with "wants_change". */
export type ResultPayload = { result: ResultChoice; note?: string };

/** May the person save? A choice is made, and a change request says what the change is. */
export function canSave(choice: ResultChoice | null, note: string): boolean {
  if (choice === null) return false;
  if (choice === "wants_change") return note.trim().length >= NOTE_MIN;
  return true;
}

/** The post body for the form as it stands, or null while Save is not allowed. */
export function payloadFor(
  choice: ResultChoice | null,
  note: string,
): ResultPayload | null {
  if (!canSave(choice, note) || choice === null) return null;
  return choice === "wants_change"
    ? { result: choice, note: note.trim() }
    : { result: choice };
}
