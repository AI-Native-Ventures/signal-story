/** The three roles, in the order the board draws them (the relay's `everything`, `run_the_day`, `see_money`). */
export type PeopleRole = "everything" | "run_the_day" | "see_money";

export const PEOPLE_ROLES: readonly PeopleRole[] = [
  "everything",
  "run_the_day",
  "see_money",
];

/** One admin in the Admins table. */
export type PeopleAdminRow = {
  id: string;
  /** Two letters in the picture: "AM". */
  initials: string;
  name: string;
  role: PeopleRole;
  /** When they were last in, already worded: "Now", "Yesterday", "1 December". */
  lastIn: string;
};

/**
 * The People and access screen's view model. Everything is already worded for display: the relay's answers are turned into
 * this by the page that loads them (`ss/settings/PeoplePage.tsx`), so the screen holds no formatting of its own.
 */
export type PeopleVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  admins: PeopleAdminRow[];
  /**
   * The stand-in for approvals. `name` is empty when nobody is named. With `options` (the admins who may stand in) the row
   * lets the person pick one, or Nobody; without them it only says who it is, as the board draws it.
   */
  standIn: {
    id?: string;
    name: string;
    options?: { id: string; name: string }[];
    /**
     * How long an approval waits for the owner before it reaches the stand-in, in minutes, as the relay keeps it
     * (`people.stand_in_after_minutes`). The board draws no editor for it in Phase 1: the page carries the relay's
     * value and writes it back with a stand-in change, so saving the stand-in never drops it.
     */
    afterMinutes?: number;
    /** Whether the named stand-in may still stand in. `false` when they were demoted or removed after being named. */
    canApprove?: boolean;
  };
  /** Whether money always waits for the owner, as the relay keeps it. The board draws this row as waiting for you. */
  moneyWaits?: boolean;
  /** "08:00". */
  dailyListTime: string;
  /** What happens to the daily list when nobody approves by then: send it as it stands, or hold it. */
  dailyListSend: boolean;
  /** "Sunday 20:00". */
  postsWhen: string;
  /** What happens to the week's posts when nobody approves by then: schedule them, or hold them. */
  postsSchedule: boolean;
  signingIn: {
    /** Sign in with an emailed link: the only way in, so the switch only shows it. */
    link: boolean;
    /** Days before a device is asked to sign in again, as typed. */
    askAgainDays: string;
    /** Tell me when a new device signs in. */
    newDevice: boolean;
    /**
     * The first two rows show what is so and cannot be changed yet (the relay keeps no setting for them in Phase 1). The
     * switch and the number are drawn as the board draws them and take no input.
     */
    fixed?: boolean;
  };
  /** A refused change, in the relay's words, shown over the table. */
  error?: string;
  /** The person may look and not change (their role does not allow it): no Change, Invite or bar. */
  readOnly?: boolean;
};

/** What Save changes hands over: only what changed, already parsed. */
export type PeoplePatch = {
  /** The admin id of the stand-in, or "" for nobody. */
  standInId?: string;
  /** How long an approval waits, carried with a stand-in change (the relay's value, unchanged: no editor draws it). */
  standInAfterMinutes?: number;
  dailyListSend?: boolean;
  postsSchedule?: boolean;
  newDevice?: boolean;
  /** Reserved: the days field, once the relay keeps a setting for it. */
  askAgainDays?: number;
};
