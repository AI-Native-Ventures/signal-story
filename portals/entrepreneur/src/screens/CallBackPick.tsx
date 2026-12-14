import { t } from "@signal-story/i18n";
import {
  Button,
  ChoicePill,
  DayTile,
  Icon,
  Notice,
  PageTitle,
  PhoneField,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  TopBarActions,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useRef, useState } from "react";
import { SUBTITLE } from "./callStyles.ts";
import {
  type CallBackDay,
  type CallBackPayload,
  type CallBackPickVm,
  callBackPayload,
  dayTiles,
  hourGone,
  parseOtherDay,
} from "./CallBackPick.vm.ts";

const HEAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-4)",
};
const GROUP: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const GROUP_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
const DAYS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const HOURS: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "repeat(4, minmax(0, 1fr))",
  gap: "var(--ss-space-8)",
};

export type CallBackPickScreenProps = {
  vm: CallBackPickVm;
  /** Save was tapped with a day and an hour picked: post this (POST /api/ss/team/calls/{id}/result). */
  onSave?: (payload: CallBackPayload) => Promise<void> | void;
  /** The post is out: Save shows its ring and ignores taps. */
  saving?: boolean;
  /** The last save did not work: the screen says so and the form keeps what was picked. */
  failed?: boolean;
  /** Every link to another page (back, alerts, account) calls this with its address on a click. Without it they are plain links. */
  onNavigate?: (href: string, event: MouseEvent<HTMLElement>) => void;
  /** The help icon: open the help sheet for this screen. Without it the icon is a link to `?help`. */
  onHelp?: (event: MouseEvent<HTMLElement>) => void;
};

type Form = {
  start: string;
  day: CallBackDay | null;
  otherDay: string;
  hour: number | null;
  note: string;
};

/** The form's own state, started from the view model and started over when the call or the starting point changes. */
function useForm(vm: CallBackPickVm) {
  const start = [
    vm.callId,
    vm.day ?? "",
    vm.otherDay,
    vm.hour ?? "",
    vm.note,
  ].join("|");
  const first = (): Form => ({
    start,
    day: vm.day,
    otherDay: vm.otherDay,
    hour: vm.hour,
    note: vm.note,
  });
  const [form, setForm] = useState<Form>(first);
  let current = form;
  if (form.start !== start) {
    // A different call (or a different starting point): start over from it, never keep what was picked for the last one.
    current = first();
    setForm(current);
  }
  const patch = (change: Partial<Form>) =>
    setForm((f) => ({ ...f, ...change }));
  return { ...current, patch };
}

/** entrepreneur/CallBackPick: the day (today, the next three, or another), the hour, a note for yourself, and Save. */
export function CallBackPickScreen({
  vm,
  onSave,
  saving = false,
  failed = false,
  onNavigate,
  onHelp,
}: CallBackPickScreenProps) {
  const go = (href: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(href, event);
  const { day, otherDay, hour, note, patch } = useForm(vm);
  const payload = callBackPayload(vm.now, day, otherDay, hour, note);
  // The saving flag arrives at the next render, so a second tap in the same batch would still see Save open. The ref
  // closes it at once; a render with saving off (the post failed, or it never started) opens it again.
  const saveOut = useRef(false);
  if (!saving) saveOut.current = false;
  const save = async () => {
    if (saveOut.current || saving || payload === null) return;
    saveOut.current = true;
    try {
      await onSave?.(payload);
    } catch {
      saveOut.current = false;
    }
  };
  // "Other" is a typed day; until it is a real day the field says what it wants.
  const otherWrong =
    day === "other" &&
    otherDay.trim() !== "" &&
    parseOtherDay(otherDay) === null;
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={go(vm.backHref)}
          wordmark={false}
          end={
            <TopBarActions
              helpHref="?help"
              alertsHref="/alerts"
              accountHref="/me"
              unread={vm.unread}
              initials={vm.initials}
              onHelp={onHelp}
              onAlerts={go("/alerts")}
              onAccount={go("/me")}
            />
          }
        />
      }
      footer={
        <StickyFooter>
          {failed ? (
            <Notice tone="danger" surface="phone">
              {t("entrepreneur.call-back-pick.failed")}
            </Notice>
          ) : null}
          <Button
            size="phone-56"
            variant="primary"
            disabled={payload === null}
            loading={saving}
            onClick={() => void save()}
          >
            {t("entrepreneur.call-back-pick.save")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={HEAD}>
        <PageTitle surface="phone">
          {t("entrepreneur.call-back-pick.title")}
        </PageTitle>
        <p style={SUBTITLE}>{vm.business}</p>
      </div>
      <div style={GROUP}>
        <span style={GROUP_LABEL}>{t("entrepreneur.call-back-pick.day")}</span>
        <div style={DAYS}>
          {dayTiles(vm.now).map((tile) => (
            <DayTile
              key={tile.offset}
              fill
              weekday={
                tile.offset === 0
                  ? t("entrepreneur.call-back-pick.today")
                  : tile.weekday
              }
              date={tile.date}
              selected={day === tile.offset}
              onChange={() => patch({ day: tile.offset })}
            />
          ))}
          <DayTile
            fill
            weekday={t("entrepreneur.call-back-pick.other")}
            date={<Icon name="calendar" size={20} />}
            selected={day === "other"}
            onChange={() => patch({ day: "other" })}
          />
        </div>
      </div>
      {day === "other" ? (
        <PhoneField
          label={t("entrepreneur.call-back-pick.otherLabel")}
          placeholder={t("entrepreneur.call-back-pick.otherExample")}
          value={otherDay}
          onChange={(value) => patch({ otherDay: value })}
          error={
            otherWrong ? t("entrepreneur.call-back-pick.otherWrong") : undefined
          }
        />
      ) : null}
      <div style={GROUP}>
        <span style={GROUP_LABEL}>{t("entrepreneur.call-back-pick.time")}</span>
        <div style={HOURS}>
          {vm.hours.map((h) => (
            <ChoicePill
              key={h}
              surface="phone"
              fill
              disabled={hourGone(vm.now, day, h)}
              selected={hour === h}
              onChange={() => patch({ hour: h })}
            >
              {`${String(h).padStart(2, "0")}:00`}
            </ChoicePill>
          ))}
        </div>
      </div>
      <PhoneField
        label={t("entrepreneur.call-back-pick.noteLabel")}
        value={note}
        onChange={(value) => patch({ note: value })}
      />
    </PhoneShell>
  );
}
