import { t } from "@signal-story/i18n";
import { Button, ChoicePill, PhoneShell, StickyFooter } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { useState } from "react";
import {
  DAY_CODES,
  type DayCode,
  HOURS_PER_WEEK_CODES,
  type HoursSend,
  type HoursVm,
  TIME_CODES,
  orderedDays,
} from "./Hours.vm.ts";
import type { HoursPerWeekCode, TimeOfDayCode } from "./Me.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { TitleBlock } from "./TeamParts.tsx";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
const GROUP: CSSProperties = { ...COLUMN, gap: "var(--ss-space-8)" };
const GROUP_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const PILLS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};

export type HoursScreenProps = {
  vm: HoursVm;
  /** Save was tapped: one request with the days, times of day and hours a week on screen. */
  onSave?: (body: HoursSend) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Hours: the days (Monday to Saturday), times of day and hours a week she can take calls in. */
export function HoursScreen({ vm, onSave, onNavigate }: HoursScreenProps) {
  const [edits, setEdits] = useState<Partial<HoursSend>>({});
  const days = edits.days ?? vm.days;
  const timesOfDay = edits.timesOfDay ?? vm.timesOfDay;
  const hoursPerWeek = edits.hoursPerWeek ?? vm.hoursPerWeek;
  const toggleDay = (day: DayCode, on: boolean) =>
    setEdits((e) => ({
      ...e,
      days: on
        ? orderedDays([...(e.days ?? vm.days), day])
        : (e.days ?? vm.days).filter((d) => d !== day),
    }));
  const toggleTime = (time: TimeOfDayCode, on: boolean) =>
    setEdits((e) => ({
      ...e,
      timesOfDay: on
        ? [...(e.timesOfDay ?? vm.timesOfDay), time]
        : (e.timesOfDay ?? vm.timesOfDay).filter((x) => x !== time),
    }));
  const send = (): HoursSend => ({
    days: orderedDays(days),
    timesOfDay: TIME_CODES.filter((x) => timesOfDay.includes(x)),
    hoursPerWeek,
  });
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.account}
          onNavigate={onNavigate}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            onClick={() => onSave?.(send())}
          >
            {t("entrepreneur.hours.save")}
          </Button>
        </StickyFooter>
      }
    >
      <TitleBlock
        title={t("entrepreneur.hours.title")}
        lede={t("entrepreneur.hours.lede")}
        large
      />
      <div style={GROUP}>
        <span style={GROUP_LABEL}>{t("entrepreneur.hours.days")}</span>
        <div style={PILLS}>
          {DAY_CODES.map((day) => (
            <ChoicePill
              key={day}
              surface="phone"
              selected={days.includes(day)}
              onChange={(on) => toggleDay(day, on)}
            >
              {t(`entrepreneur.hours.day.${day}`)}
            </ChoicePill>
          ))}
        </div>
      </div>
      <div style={GROUP}>
        <span style={GROUP_LABEL}>{t("entrepreneur.hours.timeOfDay")}</span>
        <div style={PILLS}>
          {TIME_CODES.map((time) => (
            <ChoicePill
              key={time}
              surface="phone"
              selected={timesOfDay.includes(time)}
              onChange={(on) => toggleTime(time, on)}
            >
              {t(`entrepreneur.hours.times.${time}`)}
            </ChoicePill>
          ))}
        </div>
      </div>
      <div style={GROUP}>
        <span style={GROUP_LABEL}>{t("entrepreneur.hours.hoursAWeek")}</span>
        <div style={PILLS}>
          {HOURS_PER_WEEK_CODES.map((band: HoursPerWeekCode) => (
            <ChoicePill
              key={band}
              surface="phone"
              selected={hoursPerWeek === band}
              onChange={() => setEdits((e) => ({ ...e, hoursPerWeek: band }))}
            >
              {t(`entrepreneur.hours.hoursPerWeek.${band}`)}
            </ChoicePill>
          ))}
        </div>
      </div>
    </PhoneShell>
  );
}
