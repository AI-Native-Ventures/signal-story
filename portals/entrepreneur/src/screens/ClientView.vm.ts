import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * One client she earns from but does not look after (entrepreneur/ClientView), from GET /api/ss/team/clients/{businessId}.
 * It holds no phone number: an owner's number never reaches this screen. Money is whole cents, dates are plain
 * Johannesburg days ("2026-11-12").
 */
export type StepKey = "brought_in" | "got_yes" | "got_payment";

/** Who holds a step: Signal Story, or her through a call or a chat message on that day. `null` is not on her record. */
export type StepCredit =
  | { kind: "signal_story" }
  | { kind: "call"; on: string }
  | { kind: "chat"; on: string }
  | null;

export type ClientViewVm = {
  frame: TeamFrameVm;
  id: string;
  name: string;
  /** What the business does ("Braai spot") and where ("Tembisa"). */
  trade: string;
  area: string;
  /** The day she became a client; the screen shows the month only. */
  clientSince: string;
  /** What this client earns her a month, and the share. */
  earn: { cents: number; percent: number };
  /** Always the three steps, in this order, each with who holds it and the evidence line. */
  steps: { step: StepKey; credit: StepCredit }[];
  /** What the business pays Signal Story a month. */
  paysCents: number;
  lastPayment: { on: string; state: "paid" } | null;
  /** The person who looks after the client. `null` is Signal Story. */
  lookedAfterBy: { name: string } | null;
};
