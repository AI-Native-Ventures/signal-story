import type { PeopleVm } from "../screens/People.vm.ts";
import { initialsOf, lastInText, minuteText } from "./format.ts";
import { t } from "@signal-story/i18n";
import type { AdminRowData, MeData, StandInData } from "./types.ts";

/** The notice key under `notify` that the People page's "Tell me when a new device signs in" row keeps. On unless set to false. */
export const NEW_DEVICE_NOTICE = "new_device_signs_in";

/** The posts deadline day (0 is Sunday), kept in range so one bad relay value cannot stop the page drawing. */
function postsDayOf(day: number): number {
  return Number.isInteger(day) && day >= 0 && day <= 6 ? day : 0;
}

export type PeopleData = {
  admins: AdminRowData[];
  standin: StandInData;
  me: MeData;
};

/** The People and access screen's model from what the relay says. Pure: the clock is passed in. */
export function toPeopleVm(
  data: PeopleData,
  now: Date,
  extra: { error?: string } = {},
): PeopleVm {
  const { admins, standin, me } = data;
  const named = standin.standIn;
  return {
    admins: admins.map((admin) => ({
      id: admin.id,
      initials: initialsOf(admin.name),
      name: admin.name,
      role: admin.role,
      lastIn: lastInText(admin.lastIn?.at ?? null, now),
    })),
    standIn: {
      id: named?.id ?? "",
      name: named?.name ?? "",
      // Only an admin whose role can approve may be named (the relay refuses the rest).
      options: admins
        .filter((admin) => admin.role !== "see_money")
        .map((admin) => ({ id: admin.id, name: admin.name })),
      // How long an approval waits, and whether the named person may still stand in, as the relay keeps them.
      afterMinutes: standin.afterMinutes,
      canApprove: named?.canApprove,
    },
    moneyWaits: standin.moneyWaits,
    dailyListTime: minuteText(standin.dailyList.deadlineMinute),
    dailyListSend: standin.dailyList.send,
    postsWhen: t("admin.people.postsWhen", {
      day: t(`admin.people.days.${postsDayOf(standin.posts.deadlineDay)}`),
      time: minuteText(standin.posts.deadlineMinute),
    }),
    postsSchedule: standin.posts.schedule,
    signingIn: {
      link: true,
      askAgainDays: "7",
      newDevice: me.notify[NEW_DEVICE_NOTICE] !== false,
      fixed: true,
    },
    error: extra.error,
  };
}
