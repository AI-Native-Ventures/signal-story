import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * My account (entrepreneur/Me), from GET /api/ss/team/me and the account reads behind each row. The captions are
 * the server's facts in code form: the signed day, the bank and last 4, her number, and which hours she picked.
 * No full account number is ever in this view model, only its last 4 characters.
 */
export type TimeOfDayCode = "morning" | "afternoon" | "after16";
export type HoursPerWeekCode = "under10" | "10to20" | "over20";

export type MeVm = {
  frame: TeamFrameVm;
  name: string;
  area: string;
  /** A plain day in the month she joined ("2026-10-01"); the screen shows the month. */
  sinceMonth: string;
  /** The day she signed the agreement, or `null` before she has. */
  agreementSignedOn: string | null;
  /** Where she is paid: the bank's name and the account's last 4, or `null` before payout details are saved. */
  bank: { name: string; last4: string } | null;
  hasPhoto: boolean;
  /** Her WhatsApp number as the server holds it. */
  number: string;
  /** The hours she picked, as codes; the caption joins the first time with the week band. */
  timesOfDay: TimeOfDayCode[];
  hoursPerWeek: HoursPerWeekCode;
  /** Her app language code, and its name in that language ("English", "Français"). */
  languageCode: string;
  languageName: string;
};
