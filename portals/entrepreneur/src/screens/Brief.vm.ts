/**
 * The call brief: who to call, why now, what to say and what she earns if the owner pays. It is the page an
 * entrepreneur reads before a call, so it holds no number: `phone` stays null until the dial answer comes back
 * (POST /api/ss/team/calls/{id}/dial, the only place the server returns it) and the screen then writes it on the call
 * button. Words the server writes (the tag, the say points) are shown as given.
 */
export type BriefVm = {
  /** The call, for example "c-41". The dial post goes to /api/ss/team/calls/{callId}/dial. */
  callId: string;
  /** Where the back arrow goes (the call list). */
  backHref: string;
  /** The signed-in person's initials, for the account link in the top bar. */
  initials: string;
  /** Alerts nobody has opened. Above 0 the bell has the orange dot. */
  unread: number;
  /** Why this business needs a person now, for example "Preview not opened, 3 days". Server words. */
  tag: string;
  /** The business, for example "Corner Bakery". */
  business: string;
  /** What kind of business, for example "Bakery". */
  businessType: string;
  /** Where, for example "Tembisa". */
  area: string;
  /** Which try this is (1) and how many there are (3). */
  triesUsed: number;
  triesOf: number;
  /** The owner's first name as the server sends it, for example "Ma Dlamini". */
  ownerName: string;
  /** The language she speaks, as the code the server holds ("en", "fr"). The screen writes it as a word; a code it does not know shows as sent. */
  language: string;
  /** When she said yes to a preview, ISO with the +02:00 offset. Null: the row is left out. */
  saidYesAt: string | null;
  /** When the preview was sent. Null: the row is left out. */
  previewSentAt: string | null;
  /** The best time to call, for example "After 14:00". Null: the row is left out. */
  bestTime: string | null;
  /** The three points written for this owner. Empty until the Messenger answers (or fails twice). */
  say: string[];
  /** The standard three points from the guide topic, shown while `say` is empty. */
  standardSay: string[];
  /** What the entrepreneur earns each month if she pays, in whole cents (5000 is R50). */
  earnCents: number;
  /**
   * The number as written on the call button, for example "082 555 0171". Null until the dial answer: the brief
   * itself never holds it. The button then reads just "Call".
   */
  phone: string | null;
  /** The chat with her (`/chat/{businessId}`). */
  chatHref: string;
  /** The page with the whole history and what to say back (`/calls/{id}/history`). */
  historyHref: string;
  /** Her preview. Null: "See her preview" is not drawn (there is no preview yet). */
  previewHref: string | null;
};

/** The points the screen shows: the three written for this owner, else the standard three. Never more than three. */
export function briefPoints(
  vm: Pick<BriefVm, "say" | "standardSay">,
): string[] {
  const own = vm.say.map((line) => line.trim()).filter((line) => line !== "");
  if (own.length > 0) return own.slice(0, 3);
  return vm.standardSay
    .map((line) => line.trim())
    .filter((line) => line !== "")
    .slice(0, 3);
}

/** The language on the call brief: the word for a code the portal knows, else the code as sent. */
export function languageWord(
  code: string,
  words: { en: string; fr: string },
): string {
  if (code === "en") return words.en;
  if (code === "fr") return words.fr;
  return code;
}

/** What the dial answer holds. */
export type DialAnswer = {
  /** The link to open, `tel:+27825550171`. */
  tel: string;
  /** When the call started, ISO. The server sets it once and never moves it. */
  callStartedAt: string;
};

export type DialDeps = {
  /** POST /api/ss/team/calls/{callId}/dial. */
  post: (callId: string) => Promise<DialAnswer>;
  /** Opens a `tel:` link. */
  open: (tel: string) => void;
  /** The time now in milliseconds (the clock is passed in, never read here). */
  now: () => number;
};

/** A tap on Call inside this window opens the number it already has and does not post again. */
export const DIAL_REUSE_MS = 10 * 60_000;

export type DialControl = {
  /** Handle a tap on the call button. */
  tap: (callId: string) => Promise<void>;
  /** When the call started: the first answer, never moved by a later tap. Null before the first answer. */
  callStartedAt: (callId: string) => string | null;
};

/**
 * The tap on "Call": it posts /dial, then opens the tel: link. A second tap while the post is still out joins it (one
 * post); a second tap within 10 minutes opens the number again without a post; and `callStartedAt` is the first one
 * the server answered, whatever a later answer says, so a second tap never moves it. A failed post opens nothing, keeps
 * nothing, and rejects, so the screen can say it did not work and the next tap tries again.
 */
export function createDialControl(deps: DialDeps): DialControl {
  type Known = { tel: string; postedAt: number; callStartedAt: string };
  const known = new Map<string, Known>();
  const pending = new Map<string, Promise<void>>();

  async function dial(callId: string): Promise<void> {
    const postedAt = deps.now();
    const answer = await deps.post(callId);
    const before = known.get(callId);
    known.set(callId, {
      tel: answer.tel,
      postedAt,
      callStartedAt: before?.callStartedAt ?? answer.callStartedAt,
    });
    deps.open(answer.tel);
  }

  return {
    tap(callId) {
      const have = known.get(callId);
      if (have !== undefined && deps.now() - have.postedAt < DIAL_REUSE_MS) {
        deps.open(have.tel);
        return Promise.resolve();
      }
      const inFlight = pending.get(callId);
      if (inFlight !== undefined) return inFlight;
      const run = dial(callId).finally(() => pending.delete(callId));
      pending.set(callId, run);
      return run;
    },
    callStartedAt: (callId) => known.get(callId)?.callStartedAt ?? null,
  };
}
