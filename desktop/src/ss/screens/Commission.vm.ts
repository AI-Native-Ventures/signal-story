/** The three steps that earn a share, in the order a client moves through them. */
export const COMMISSION_STEPS = [
  "brought_in",
  "got_yes",
  "got_payment",
] as const;
export type CommissionStep = (typeof COMMISSION_STEPS)[number];

/** The holder a step goes back to when no entrepreneur won it. */
export const SIGNAL_STORY = "signal_story";

/** One row of "Who won each step": a client, who holds each step, and what that earns. Money is whole cents. */
export type CommissionRowVm = {
  id: string;
  client: { name: string; initials: string };
  /** The entrepreneur who holds the steps marked true; null when Signal Story holds all three ("None"). */
  entrepreneur: { id: string; name: string } | null;
  steps: Record<CommissionStep, boolean>;
  /**
   * Who holds each step: an entrepreneur's id, or `signal_story`. A row can be split (one person brought the client in,
   * another got the yes), so `entrepreneur` and `steps` alone do not say who holds a step; this does.
   */
  holders: Record<CommissionStep, string>;
  /** Names of the holders on this row by id, for one who is not in the screen's `holders` list (left or paused). */
  holderNames?: Record<string, string>;
  /** Their share of this client, in basis points (3000 is 30%), as the server worked it out. */
  shareBps: number;
  /** What they earn from this client in a month, in cents, as the server worked it out. */
  earnsCents: number;
};

/** An open query: an entrepreneur says a step is theirs, with the evidence the server found. */
export type CommissionQueryVm = {
  id: string;
  /** "1 day": how long it has waited. */
  age: string;
  entrepreneur: { id: string; name: string; firstName: string };
  business: string;
  step: CommissionStep;
  /** What the entrepreneur wrote. */
  message: string;
  evidence: {
    offerSent: string;
    calledOn: string;
    callMinutes: number;
    ownerSaidYesAfterMinutes: number;
    /** Who holds the step now. */
    onRecord: string;
  };
  /** What giving him the step would make his share, as the server worked it out. */
  afterGiving: { shareBps: number; earnsCents: number };
};

/** The Commission screen's view model. */
export type CommissionVm = {
  needsCount?: number;
  /** What this person may do. Without `changePrices` there is no Change and no query button: the page only reads. */
  can: { changePrices: boolean };
  tiles: {
    clientsWithCommission: number;
    commissionThisMonthCents: number;
    queriesOpen: number;
    changedThisMonth: number;
  };
  query: CommissionQueryVm | null;
  /** "All entrepreneurs", or the one the table is narrowed to. */
  filterLabel: string;
  rows: CommissionRowVm[];
  /** Everyone a step can go to (the entrepreneurs); Signal Story is always offered too. */
  holders: Array<{ id: string; name: string }>;
  page: { from: number; to: number; total: number };
};

/** What "Save change" in the Change dialog sends: the steps of one client that now have a different holder, and only those. */
export type StepChange = {
  rowId: string;
  holders: Partial<Record<CommissionStep, string>>;
};

/** What "Give him the step" sends. */
export type GiveStep = { queryId: string; step: CommissionStep; to: string };
