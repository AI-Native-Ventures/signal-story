import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Card,
  NumberField,
  SettingRow,
  SettingsLayout,
  Switch,
  Table,
  WithUnit,
} from "@signal-story/ui";
import { useId } from "react";
import type {
  NumberQuality,
  SettingsNumbersPatch,
  SettingsNumbersVm,
} from "./SettingsNumbers.vm.ts";
import { UnsavedBar } from "./UnsavedBar.tsx";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/SettingsNumbers: the sending numbers, then when and how fast messages go. Library components throughout; the
// frame is the library's SettingsLayout. The "You approve each day's list" switch is on and stays on (owner ruling,
// until Phase 6).
// Scanned by tools/pixel/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SettingsNumbersScreenProps = {
  vm: SettingsNumbersVm;
  /** Called with each valid edit as it is made. */
  onChange?: (patch: SettingsNumbersPatch) => void;
  /**
   * Called once with everything changed since the last save, when Save is clicked and no field shows an error. The bar
   * and the edits stay until the promise resolves. Reject with a `SettingsSaveError` to show the server's message under
   * each field it names; any other rejection shows "Your changes were not saved. Try again." in the bar.
   */
  onSave?: (patch: SettingsNumbersPatch) => Promise<void> | void;
  onUndo?: () => void;
};

/** The saved settings, as the person edits them. Nothing live (sent today, nav counts) belongs here. */
type Draft = {
  chats: Record<string, string>;
  on: Record<string, boolean>;
  windowStart: string;
  /** The end of the window: read only, but the start is checked against it. */
  windowEnd: string;
  /** "3 to 6", as typed. */
  gap: string;
  slowDown: boolean;
};

const toDraft = (vm: SettingsNumbersVm): Draft => ({
  chats: Object.fromEntries(
    vm.numbers.map((n) => [n.id, String(n.newChatsPerDay)]),
  ),
  on: Object.fromEntries(vm.numbers.map((n) => [n.id, n.on])),
  windowStart: vm.windowStart,
  windowEnd: vm.windowEnd,
  gap: `${vm.gapMinutes.min} to ${vm.gapMinutes.max}`,
  slowDown: vm.slowDownOnQualityDrop,
});

// The settings table (plan, "Settings added"): the window may only narrow 08:00 to 18:00; a gap is 20 to 3600 seconds,
// which in whole minutes is 1 to 60.
const WINDOW_FLOOR = "08:00";
const GAP_MIN_MINUTES = 1;
const GAP_MAX_MINUTES = 60;
const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;
const parseGap = (text: string) => {
  const m = /^\s*(\d{1,3})\s+to\s+(\d{1,3})\s*$/i.exec(text);
  return m ? { min: Number(m[1]), max: Number(m[2]) } : undefined;
};
const parseChats = (text: string) =>
  /^\d{1,3}$/.test(text.trim()) ? Number(text.trim()) : undefined;

const chatsKey = (id: string) => `numbers.${id}.newChatsPerDay`;

type Errors = {
  chats: Record<string, string | undefined>;
  windowStart?: string;
  gap?: string;
};

function errorsOf(draft: Draft, ids: readonly string[]): Errors {
  const errors: Errors = { chats: {} };
  for (const id of ids) {
    if (parseChats(draft.chats[id] ?? "") === undefined)
      errors.chats[id] = t("settingsNumbers.errors.chats");
  }
  const start = draft.windowStart.trim();
  if (!TIME.test(start))
    errors.windowStart = t("settingsNumbers.errors.timeShape");
  else if (start < WINDOW_FLOOR)
    errors.windowStart = t("settingsNumbers.errors.windowFloor", {
      floor: WINDOW_FLOOR,
    });
  else if (start >= draft.windowEnd)
    errors.windowStart = t("settingsNumbers.errors.windowOrder", {
      end: draft.windowEnd,
    });
  const gap = parseGap(draft.gap);
  if (!gap) errors.gap = t("settingsNumbers.errors.gapShape");
  else if (gap.min < GAP_MIN_MINUTES || gap.max > GAP_MAX_MINUTES)
    errors.gap = t("settingsNumbers.errors.gapRange");
  else if (gap.min > gap.max) errors.gap = t("settingsNumbers.errors.gapOrder");
  return errors;
}

const hasErrors = (e: Errors) =>
  Boolean(e.windowStart || e.gap || Object.values(e.chats).some(Boolean));

/** What differs between two drafts, with parsed values. Fields that do not pass the checks are left out. */
function patchOf(
  from: Draft,
  to: Draft,
  ids: readonly string[],
): SettingsNumbersPatch {
  const patch: SettingsNumbersPatch = {};
  const rows: NonNullable<SettingsNumbersPatch["numbers"]> = [];
  for (const id of ids) {
    const row: { id: string; newChatsPerDay?: number; on?: boolean } = { id };
    const chats = parseChats(to.chats[id] ?? "");
    if (chats !== undefined && to.chats[id] !== from.chats[id])
      row.newChatsPerDay = chats;
    if (to.on[id] !== from.on[id]) row.on = to.on[id];
    if (Object.keys(row).length > 1) rows.push(row);
  }
  if (rows.length > 0) patch.numbers = rows;
  const errors = errorsOf(to, ids);
  if (to.windowStart !== from.windowStart && !errors.windowStart)
    patch.windowStart = to.windowStart.trim();
  const gap = parseGap(to.gap);
  if (to.gap !== from.gap && gap && !errors.gap) patch.gapMinutes = gap;
  if (to.slowDown !== from.slowDown) patch.slowDownOnQualityDrop = to.slowDown;
  return patch;
}

const QUALITY_TONE: Record<NumberQuality, BadgeTone> = {
  high: "success",
  medium: "attention",
  low: "danger",
};

/** Settings, Sending numbers. */
export function SettingsNumbersScreen({
  vm,
  onChange,
  onSave,
  onUndo,
}: SettingsNumbersScreenProps) {
  const ids = useId();
  const rowIds = vm.numbers.map((n) => n.id);
  const { draft, base, visible, saving, failure, edit, undo, save } =
    useSettingsDraft(vm, toDraft);
  const errors = errorsOf(draft, rowIds);
  const server = failure?.fields ?? {};

  /** Applies an edit to the draft and tells the parent what it changed, when the change is valid. */
  const change = (
    update: (d: Draft) => Draft,
    only: keyof SettingsNumbersPatch,
    clears: readonly string[] = [],
  ) => {
    const next = update(draft);
    edit(() => next, clears);
    const value = patchOf(draft, next, rowIds)[only];
    if (value !== undefined) onChange?.({ [only]: value });
  };

  // A server message with no field on this screen to sit under still has to be said.
  const shownKeys = new Set([
    "windowStart",
    "gapMinutes",
    ...rowIds.map(chatsKey),
  ]);
  const unplaced =
    failure !== undefined &&
    (failure.general || Object.keys(server).some((k) => !shownKeys.has(k)));

  const rows = vm.numbers.map((n) => ({
    id: n.id,
    cells: {
      number: <b>{n.name}</b>,
      brand: n.brand,
      quality: (
        <Badge tone={QUALITY_TONE[n.quality]}>
          {t(`settingsNumbers.quality.${n.quality}`)}
        </Badge>
      ),
      newChats: (
        <WithUnit>
          <NumberField
            ariaLabel={t("settingsNumbers.newChatsLabel", { name: n.name })}
            value={draft.chats[n.id] ?? ""}
            error={errors.chats[n.id] ?? server[chatsKey(n.id)]}
            onChange={(value) =>
              change(
                (d) => ({ ...d, chats: { ...d.chats, [n.id]: value } }),
                "numbers",
                [chatsKey(n.id)],
              )
            }
          />
        </WithUnit>
      ),
      sentToday: n.sentToday,
      on: (
        <Switch
          surface="admin"
          label={t("settingsNumbers.onLabel", { name: n.name })}
          checked={draft.on[n.id] ?? false}
          onChange={(checked) =>
            change(
              (d) => ({ ...d, on: { ...d.on, [n.id]: checked } }),
              "numbers",
            )
          }
        />
      ),
    },
  }));

  const blocked = hasErrors(errors);
  return (
    <SettingsLayout
      active="numbers"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("settingsNumbers.title")}
      after={
        visible ? (
          <UnsavedBar
            saveBlocked={blocked}
            saving={saving}
            failed={unplaced}
            onUndo={() => {
              undo();
              onUndo?.();
            }}
            onSave={() => {
              const patch = patchOf(base, draft, rowIds);
              void save(() =>
                Object.keys(patch).length > 0 ? onSave?.(patch) : undefined,
              );
            }}
          />
        ) : undefined
      }
    >
      <Card>
        <Table
          label={t("settingsNumbers.tableLabel")}
          columns={[
            { key: "number", header: t("settingsNumbers.columns.number") },
            { key: "brand", header: t("settingsNumbers.columns.brand") },
            { key: "quality", header: t("settingsNumbers.columns.quality") },
            {
              key: "newChats",
              header: t("settingsNumbers.columns.newChats"),
              align: "right",
            },
            {
              key: "sentToday",
              header: t("settingsNumbers.columns.sentToday"),
              align: "right",
            },
            { key: "on", header: t("settingsNumbers.columns.on") },
          ]}
          rows={rows}
        />
      </Card>
      <Card title={t("settingsNumbers.sending.title")}>
        <div>
          <SettingRow label={t("settingsNumbers.sending.window")}>
            <WithUnit
              unit={t("settingsNumbers.sending.windowEnd", {
                end: draft.windowEnd,
              })}
            >
              <NumberField
                width={120}
                inputMode="text"
                ariaLabel={t("settingsNumbers.sending.windowStartLabel")}
                value={draft.windowStart}
                error={errors.windowStart ?? server.windowStart}
                onChange={(value) =>
                  change((d) => ({ ...d, windowStart: value }), "windowStart", [
                    "windowStart",
                  ])
                }
              />
            </WithUnit>
          </SettingRow>
          <SettingRow label={t("settingsNumbers.sending.gap")}>
            <WithUnit unit={t("settingsNumbers.sending.gapUnit")}>
              <NumberField
                inputMode="text"
                ariaLabel={t("settingsNumbers.sending.gapLabel")}
                value={draft.gap}
                error={errors.gap ?? server.gapMinutes}
                onChange={(value) =>
                  change((d) => ({ ...d, gap: value }), "gapMinutes", [
                    "gapMinutes",
                  ])
                }
              />
            </WithUnit>
          </SettingRow>
          <SettingRow
            labelId={`${ids}-approve`}
            label={t("settingsNumbers.sending.approve")}
          >
            {/* Fixed on until Phase 6: a click changes nothing and no edit is reported. The hint is hidden text, so
                it is read out with the name but is not part of what the board shows. */}
            <span id={`${ids}-approve-hint`} hidden>
              {t("settingsNumbers.sending.approveHint")}
            </span>
            <Switch
              surface="admin"
              labelledBy={`${ids}-approve ${ids}-approve-hint`}
              checked={true}
              onChange={() => {}}
            />
          </SettingRow>
          <SettingRow
            labelId={`${ids}-slow`}
            label={t("settingsNumbers.sending.slowDown")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-slow`}
              checked={draft.slowDown}
              onChange={(checked) =>
                change(
                  (d) => ({ ...d, slowDown: checked }),
                  "slowDownOnQualityDrop",
                )
              }
            />
          </SettingRow>
        </div>
      </Card>
    </SettingsLayout>
  );
}
