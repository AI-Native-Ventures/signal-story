import type { HoursPerWeekCode, TimeOfDayCode } from "./Me.vm.ts";
import type { TeamFrameVm } from "./TeamFrame.tsx";

/** The days she can be sent calls: Monday to Saturday. Sunday is not drawn and never sent. */
export type DayCode = "mon" | "tue" | "wed" | "thu" | "fri" | "sat";

export const DAY_CODES: DayCode[] = ["mon", "tue", "wed", "thu", "fri", "sat"];
export const TIME_CODES: TimeOfDayCode[] = ["morning", "afternoon", "after16"];
export const HOURS_PER_WEEK_CODES: HoursPerWeekCode[] = [
  "under10",
  "10to20",
  "over20",
];

/**
 * My hours (entrepreneur/Hours), from GET /api/ss/team/me/hours: the days, times of day and hours a week she
 * picked. Save posts all three in one request.
 */
export type HoursVm = {
  frame: TeamFrameVm;
  days: DayCode[];
  timesOfDay: TimeOfDayCode[];
  hoursPerWeek: HoursPerWeekCode;
};

/** What Save posts to PUT /api/ss/team/me/hours, in one request. */
export type HoursSend = {
  days: DayCode[];
  timesOfDay: TimeOfDayCode[];
  hoursPerWeek: HoursPerWeekCode;
};

/** Her days as picked, in week order, whatever order the picks happened in. */
export function orderedDays(days: readonly DayCode[]): DayCode[] {
  return DAY_CODES.filter((d) => days.includes(d));
}
