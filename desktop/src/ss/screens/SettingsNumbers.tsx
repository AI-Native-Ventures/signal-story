import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Card,
  NumberField,
  Switch,
  Table,
} from "@signal-story/ui";
import { useId } from "react";
import {
  SettingRow,
  SettingsLayout,
  UnsavedBar,
  WithUnit,
} from "./SettingsLayout.tsx";
import type {
  NumberQuality,
  SettingsNumbersPatch,
  SettingsNumbersVm,
} from "./SettingsNumbers.vm.ts";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/SettingsNumbers: the sending numbers, then when and how fast messages go. Library components throughout; the
// frame is SettingsLayout. The "You approve each day's list" switch is on and stays on (owner ruling, until Phase 6).
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SettingsNumbersScreenProps = {
  vm: SettingsNumbersVm;
  /** Called with each valid edit as it is made. */
  onChange?: (patch: SettingsNumbersPatch) => void;
  /** Called once with everything changed since the last save. Not called while a field shows an error. */
  onSave?: (patch: SettingsNumbersPatch) => void;
  onUndo?: () => void;
};

type Draft = {
  chats: Record<string, string>;
  on: Record<string, boolean>;
  windowStart: string;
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
  gap: `${vm.gapMinutes.min} to ${vm.gapMinutes.max}`,
  slowDown: vm.slowDownOnQualityDrop,
});

const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;
const parseGap = (text: string) => {
  const m = /^\s*(\d{1,3})\s+to\s+(\d{1,3})\s*$/i.exec(text);
  return m ? { min: Number(m[1]), max: Number(m[2]) } : undefined;
};
const parseChats = (text: string) =>
  /^\d{1,3}$/.test(text.trim()) ? Number(text.trim()) : undefined;

type Errors = {
  chats: Record<string, string | undefined>;
  windowStart?: string;
  gap?: string;
};

function errorsOf(draft: Draft, vm: SettingsNumbersVm): Errors {
  const errors: Errors = { chats: {} };
  for (const n of vm.numbers) {
    if (parseChats(draft.chats[n.id] ?? "") === undefined)
      errors.chats[n.id] = t("settingsNumbers.errors.chats");
  }
  const start = draft.windowStart.trim();
  if (!TIME.test(start))
    errors.windowStart = t("settingsNumbers.errors.timeShape");
  else if (start >= vm.windowEnd)
    errors.windowStart = t("settingsNumbers.errors.windowOrder", {
      end: vm.windowEnd,
    });
  const gap = parseGap(draft.gap);
  if (!gap) errors.gap = t("settingsNumbers.errors.gapShape");
  else if (gap.min > gap.max) errors.gap = t("settingsNumbers.errors.gapOrder");
  return errors;
}

const hasErrors = (e: Errors) =>
  Boolean(e.windowStart || e.gap || Object.values(e.chats).some(Boolean));

/** What differs between the saved copy and the draft, with parsed values. Invalid fields are left out. */
function patchOf(base: Draft, draft: Draft, vm: SettingsNumbersVm) {
  const patch: SettingsNumbersPatch = {};
  const rows: NonNullable<SettingsNumbersPatch["numbers"]> = [];
  for (const n of vm.numbers) {
    const row: { id: string; newChatsPerDay?: number; on?: boolean } = {
      id: n.id,
    };
    const chats = parseChats(draft.chats[n.id] ?? "");
    if (chats !== undefined && draft.chats[n.id] !== base.chats[n.id])
      row.newChatsPerDay = chats;
    if (draft.on[n.id] !== base.on[n.id]) row.on = draft.on[n.id];
    if (Object.keys(row).length > 1) rows.push(row);
  }
  if (rows.length > 0) patch.numbers = rows;
  const start = draft.windowStart.trim();
  if (draft.windowStart !== base.windowStart && TIME.test(start))
    patch.windowStart = start;
  const gap = parseGap(draft.gap);
  if (draft.gap !== base.gap && gap && gap.min <= gap.max)
    patch.gapMinutes = gap;
  if (draft.slowDown !== base.slowDown)
    patch.slowDownOnQualityDrop = draft.slowDown;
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
  const { draft, base, shown, edit, undo, commit } = useSettingsDraft(
    vm,
    toDraft,
  );
  const errors = errorsOf(draft, vm);

  /** Applies an edit to the draft and tells the parent what it changed, when the change is valid. */
  const change = (
    update: (d: Draft) => Draft,
    only: (patch: SettingsNumbersPatch) => SettingsNumbersPatch,
  ) => {
    const next = update(draft);
    edit(() => next);
    const patch = Object.fromEntries(
      Object.entries(only(patchOf(draft, next, vm))).filter(
        ([, value]) => value !== undefined,
      ),
    );
    if (Object.keys(patch).length > 0) onChange?.(patch);
  };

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
            error={errors.chats[n.id]}
            onChange={(value) =>
              change(
                (d) => ({ ...d, chats: { ...d.chats, [n.id]: value } }),
                (p) => ({ numbers: p.numbers }),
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
              (p) => ({ numbers: p.numbers }),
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
      needsCount={vm.needsCount}
      heading={t("settingsNumbers.title")}
      bar={
        shown ? (
          <UnsavedBar
            saveBlocked={blocked}
            onUndo={() => {
              undo();
              onUndo?.();
            }}
            onSave={() => {
              if (blocked) return;
              onSave?.(patchOf(base, draft, vm));
              commit();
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
                end: vm.windowEnd,
              })}
            >
              <NumberField
                width={120}
                inputMode="text"
                ariaLabel={t("settingsNumbers.sending.windowStartLabel")}
                value={draft.windowStart}
                error={errors.windowStart}
                onChange={(value) =>
                  change(
                    (d) => ({ ...d, windowStart: value }),
                    (p) => ({ windowStart: p.windowStart }),
                  )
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
                error={errors.gap}
                onChange={(value) =>
                  change(
                    (d) => ({ ...d, gap: value }),
                    (p) => ({ gapMinutes: p.gapMinutes }),
                  )
                }
              />
            </WithUnit>
          </SettingRow>
          <SettingRow
            labelId={`${ids}-approve`}
            label={t("settingsNumbers.sending.approve")}
          >
            {/* Fixed on until Phase 6: a click changes nothing and no edit is reported. */}
            <Switch
              surface="admin"
              labelledBy={`${ids}-approve`}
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
                  (p) => ({ slowDownOnQualityDrop: p.slowDownOnQualityDrop }),
                )
              }
            />
          </SettingRow>
        </div>
      </Card>
    </SettingsLayout>
  );
}
