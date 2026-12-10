import type { ApplicationSource, Rating } from "./Applications.vm.ts";

// The view model of one application (admin/Application): who applied, the voice note with its rating and four checks, her
// answers, the steps to start, and the room there is. Plain data; the price is whole cents.

/** The seven steps from applying to taking calls, in order. */
export type StepId =
  | "applied"
  | "approval"
  | "agreement"
  | "training"
  | "practice"
  | "trial"
  | "payout";
export const STEP_IDS: readonly StepId[] = [
  "applied",
  "approval",
  "agreement",
  "training",
  "practice",
  "trial",
  "payout",
];

export type StepState = "done" | "current" | "todo";

export type ApplicationStep = {
  id: StepId;
  state: StepState;
  /** The words at the right of a step that has happened ("Today"). Worded by the server. */
  when?: string;
  /** How many lessons (training) or calls (trial) the step is. */
  count?: number;
};

/** What the four checks on the voice note found. */
export type VoiceChecks = {
  clearAndEasy: boolean;
  explainedOffer: boolean;
  /** The price she gave a month, in cents, or null when she gave none. */
  priceCents: number | null;
  askedNextStep: boolean;
};

export type ApplicationVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  applicant: {
    id: string;
    name: string;
    area: string;
    /** "New". Worded by the server. */
    stateText: string;
  };
  /** The rating chip beside "Her voice note". Null is not scored yet. */
  rating: Rating | null;
  /** The voice note, or null when the invite skipped it. */
  voice: {
    src: string;
    /** Seconds. */
    duration: number;
    /** One number from 0 to 1 for each bar. */
    peaks: number[];
    /** Where the player stands, in seconds. */
    startAt?: number;
  } | null;
  /** The four checks, or null when there is no voice note or it has not been checked. */
  checks: VoiceChecks | null;
  answers: {
    area: string;
    /** "Zulu, English" */
    speaks: string;
    hoursAWeek: number;
    /** "mostly mornings" */
    hoursNote?: string;
    soldByPhone: boolean;
    /** "2 years in a call centre" */
    soldByPhoneNote?: string;
    phone: "smartphone";
    whatsapp: { number: string; confirmed: boolean };
    source: ApplicationSource;
  };
  steps: ApplicationStep[];
  room: {
    active: number;
    maxActive: number;
    callsWaiting: number;
    /** Other entrepreneurs in her area. */
    othersInArea: number;
  };
  /** Whether the person looking holds ApproveEntrepreneurs. Without it Approve is not drawn. */
  canApprove: boolean;
};
