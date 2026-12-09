import { t } from "@signal-story/i18n";
import { Card, DayBars, HairlineRow } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { InlineBadge } from "./InlineBadge.tsx";
import type { ProfileVm } from "./ProfileScreen.vm.ts";

// "Doing now" (what it is on, and how many wait) and the chart of the last 14 days.

const STACK: CSSProperties = { display: "flex", flexDirection: "column" };
const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };
const STRONG: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};
const RANGE: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};

const DAY = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
  // The day is a calendar date, not a moment: read it as UTC so no zone moves it.
  timeZone: "UTC",
});

/** `2026-11-26` -> "Thu 26 Nov". */
function dayLabel(day: string): string {
  return DAY.format(new Date(`${day}T00:00:00Z`)).replace(",", "");
}

export function DoingNow({
  vm,
}: {
  vm: Pick<ProfileVm, "doingNow" | "waiting">;
}) {
  return (
    <Card title={t("p6.agentProfile.doingNow.title")}>
      <div style={STACK}>
        {vm.doingNow.map((job) => (
          <HairlineRow key={`${job.business}:${job.place}`} surface="admin">
            <span style={MUTED}>{`${job.business}, ${job.place}`}</span>
            <span style={STRONG}>
              <InlineBadge tone="info">{job.what}</InlineBadge>
            </span>
          </HairlineRow>
        ))}
        <HairlineRow surface="admin" ruled={false}>
          <span style={MUTED}>{t("p6.agentProfile.doingNow.waiting")}</span>
          <span style={STRONG}>{vm.waiting}</span>
        </HairlineRow>
      </div>
    </Card>
  );
}

export function PerDay({
  vm,
}: {
  vm: Pick<ProfileVm, "perDay" | "perDayTitle" | "perDayUnit">;
}) {
  const counts = vm.perDay.map((day) => day.count);
  const max = Math.max(1, ...counts);
  const min = counts.length === 0 ? 0 : Math.min(...counts);
  return (
    <Card
      title={vm.perDayTitle}
      action={
        <span style={RANGE}>
          {t("p6.agentProfile.perDay.range", { days: vm.perDay.length })}
        </span>
      }
    >
      <DayBars
        bars={vm.perDay.map((day) => ({
          label: dayLabel(day.day),
          value: day.count,
          text: `${day.count} ${vm.perDayUnit}`,
        }))}
        max={max}
        current={vm.perDay.length - 1}
        summary={t("p6.agentProfile.perDay.summary", {
          title: vm.perDayTitle,
          days: vm.perDay.length,
          min,
          max,
        })}
        labelHeading={t("p6.agentProfile.perDay.day")}
        valueHeading={vm.perDayTitle}
      />
    </Card>
  );
}
