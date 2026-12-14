import type { AvatarTone } from "@signal-story/ui";
import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Earnings (entrepreneur/Earn, and EarnEmpty when she has no rows yet), from GET /api/ss/team/earnings.
 * Every figure is the server's: the tiles are commissionCents, supportCents and totalCents straight from the
 * response, and each row's amount is that line's cents. Nothing is added up here. Support pay in the tiles is
 * support plus cover (ruling 9), as the server sends it. Money is whole cents, dates are plain Johannesburg days.
 */
export type EarnCaption =
  /** "{percent}% of {amount}": her share of what the business pays. */
  | { kind: "percentOf"; percent: number; cents: number }
  /** The support line for a client she looks after. */
  | { kind: "lookingAfter" }
  /** "{percent}% each": the grouped rest, one share on each. */
  | { kind: "eachPercent"; percent: number };

export type EarnRowVm = {
  id: string;
  /** The initials in the round tile ("NB", or "8" for the grouped rest). */
  initials: string;
  tone: AvatarTone;
  name: string;
  caption: EarnCaption;
  /** What this line earned her, in whole cents. Drawn with a plus. */
  amountCents: number;
};

export type EarnVm = {
  frame: TeamFrameVm;
  /** Her name on the card, as the server writes it in capitals ("THABO MOKOENA"). */
  nameOnCard: string;
  /** A plain day in the month she earned in ("2026-12-01"); the screen shows the month. */
  month: string;
  /** The day this month's money pays out ("2026-12-31"). */
  payDate: string;
  commissionCents: number;
  supportCents: number;
  totalCents: number;
  /** This month's lines, newest purpose first as the server orders them. Empty is the EarnEmpty board. */
  rows: EarnRowVm[];
  /** The share for each step she wins, for the empty state's line, as a whole percent. */
  stepPercent: number;
};
