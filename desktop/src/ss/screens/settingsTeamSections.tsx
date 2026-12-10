import { t } from "@signal-story/i18n";
import type { FormSectionSpec } from "./settingsForm.ts";

// The cards of Settings, Entrepreneurs, as data: each row is the setting key it sends (plan, "Settings added"), its words, and
// the values a choice may hold. The words are the board's.

/** The Entrepreneurs settings page's cards. */
export function settingsTeamSections(): FormSectionSpec[] {
  return [
    {
      id: "joining",
      title: t("settingsTeam.joining.title"),
      rows: [
        {
          kind: "choice",
          key: "apply.who_can_apply",
          label: t("settingsTeam.joining.whoCanApply"),
          options: [
            { value: "anyone", label: t("settingsTeam.joining.anyone") },
            { value: "invited", label: t("settingsTeam.joining.invited") },
          ],
        },
        {
          kind: "choice",
          key: "entrepreneurs.approval_by",
          label: t("settingsTeam.joining.approvedBy"),
          options: [
            { value: "admin", label: t("settingsTeam.joining.you") },
            {
              value: "agent_clear",
              label: t("settingsTeam.joining.agentClear"),
            },
          ],
        },
        {
          kind: "number",
          key: "entrepreneurs.max_active",
          label: t("settingsTeam.joining.maxActive"),
          note: t("settingsTeam.joining.maxActiveNote"),
          min: 1,
          max: 100,
        },
        {
          kind: "number",
          key: "entrepreneurs.trial_calls",
          label: t("settingsTeam.joining.trialCalls"),
          unit: t("settingsTeam.joining.trialCallsUnit"),
          min: 1,
          max: 50,
        },
        {
          kind: "fixed",
          id: "calls-made-on",
          label: t("settingsTeam.joining.callsFrom"),
          value: <b>{t("settingsTeam.joining.callsFromValue")}</b>,
        },
      ],
    },
    {
      id: "pausing",
      title: t("settingsTeam.pausing.title"),
      rows: [
        {
          kind: "number",
          key: "entrepreneurs.pause_after_days",
          label: t("settingsTeam.pausing.afterDays"),
          unit: t("settingsTeam.pausing.afterDaysUnit"),
          min: 1,
          max: 365,
        },
        {
          kind: "number",
          key: "entrepreneurs.pause_after_complaints",
          label: t("settingsTeam.pausing.afterComplaints"),
          min: 1,
          max: 100,
        },
        {
          kind: "choice",
          key: "entrepreneurs.break_pay",
          label: t("settingsTeam.pausing.breakPay"),
          options: [
            { value: "nothing", label: t("settingsTeam.pausing.nothing") },
            { value: "normal", label: t("settingsTeam.pausing.normal") },
          ],
        },
        {
          kind: "choice",
          key: "entrepreneurs.cover_paid_when",
          label: t("settingsTeam.pausing.coverPaid"),
          note: t("settingsTeam.pausing.coverPaidNote"),
          options: [
            { value: "work_days", label: t("settingsTeam.pausing.workDays") },
            { value: "every_day", label: t("settingsTeam.pausing.everyDay") },
          ],
        },
        {
          kind: "choice",
          key: "entrepreneurs.cover_pays",
          label: t("settingsTeam.pausing.coverPays"),
          options: [
            {
              value: "absent_earns",
              label: t("settingsTeam.pausing.absentEarns"),
            },
            {
              value: "support_only",
              label: t("settingsTeam.pausing.supportOnly"),
            },
          ],
        },
        {
          kind: "fixed",
          id: "success-covers",
          label: t("settingsTeam.pausing.successCovers"),
          value: <b>{t("settingsTeam.pausing.successCoversValue")}</b>,
        },
      ],
    },
    {
      id: "leaving",
      title: t("settingsTeam.leaving.title"),
      rows: [
        {
          kind: "choice",
          key: "entrepreneurs.leave_commission",
          label: t("settingsTeam.leaving.commission"),
          options: [
            { value: "stops", label: t("settingsTeam.leaving.stops") },
            { value: "carries_on", label: t("settingsTeam.leaving.carriesOn") },
          ],
        },
        {
          kind: "choice",
          key: "entrepreneurs.leave_clients_to",
          label: t("settingsTeam.leaving.clientsTo"),
          options: [
            { value: "another", label: t("settingsTeam.leaving.another") },
            { value: "success", label: t("settingsTeam.leaving.success") },
          ],
        },
      ],
    },
    {
      id: "recruiting",
      title: t("settingsTeam.recruiting.title"),
      rows: [
        {
          kind: "switch",
          key: "entrepreneurs.recruiting",
          label: t("settingsTeam.recruiting.allowed"),
        },
        {
          kind: "money",
          key: "entrepreneurs.recruiting_reward",
          label: t("settingsTeam.recruiting.reward"),
        },
      ],
    },
  ];
}
