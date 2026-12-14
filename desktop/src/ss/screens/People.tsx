import { t } from "@signal-story/i18n";
import {
  Avatar,
  Badge,
  type BadgeTone,
  Button,
  Card,
  ChoicePill,
  NumberField,
  Notice,
  SettingRow,
  SettingsLayout,
  Switch,
  Table,
  VisuallyHidden,
  WithUnit,
  isPlainLeftClick,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import {
  PEOPLE_ROLES,
  type PeoplePatch,
  type PeopleRole,
  type PeopleVm,
} from "./People.vm.ts";
import { UnsavedBar } from "./UnsavedBar.tsx";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/SettingsPeople: Settings, People and access. The admins and what each may do, what happens when nobody approves in
// time, and how signing in works. Library components throughout; the frame is the library's SettingsLayout.
// A role is changed on its own (one press, one relay call, one line in the activity log); the stand-in rules and the sign-in
// rows are the page's batch, saved with the unsaved bar.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type PeopleScreenProps = {
  vm: PeopleVm;
  /** A role was picked for an admin (the row's Change opens the three roles). */
  onChangeRole?: (adminId: string, role: PeopleRole) => void;
  /** "What each role can do" was followed with a plain left click. */
  onOpenRoles?: () => void;
  /** "Invite a person" was pressed. */
  onInvite?: () => void;
  /** Called once with everything changed since the last save, when Save changes is pressed and no field shows an error. */
  onSave?: (patch: PeoplePatch) => Promise<void> | void;
  onUndo?: () => void;
};

type Draft = {
  standInId: string;
  /** Carried from the relay, never edited here (the board draws no editor): it travels with a stand-in change. */
  standInAfterMinutes?: number;
  dailyListSend: boolean;
  postsSchedule: boolean;
  newDevice: boolean;
  askAgainDays: string;
};

const toDraft = (vm: PeopleVm): Draft => ({
  standInId: vm.standIn.id ?? "",
  standInAfterMinutes: vm.standIn.afterMinutes,
  dailyListSend: vm.dailyListSend,
  postsSchedule: vm.postsSchedule,
  newDevice: vm.signingIn.newDevice,
  askAgainDays: vm.signingIn.askAgainDays,
});

const ASK_MIN = 1;
const ASK_MAX = 90;
const WHOLE = /^\d{1,3}$/;
const daysOf = (text: string) =>
  WHOLE.test(text.trim()) ? Number(text.trim()) : undefined;

function askAgainError(draft: Draft, fixed: boolean): string | undefined {
  if (fixed) return undefined;
  const days = daysOf(draft.askAgainDays);
  return days === undefined || days < ASK_MIN || days > ASK_MAX
    ? t("admin.people.errors.askAgain", { min: ASK_MIN, max: ASK_MAX })
    : undefined;
}

function patchOf(from: Draft, to: Draft, fixed: boolean): PeoplePatch {
  const patch: PeoplePatch = {};
  if (to.standInId !== from.standInId) {
    patch.standInId = to.standInId;
    // The wait travels with the stand-in change, at the relay's own value (nobody edits it here).
    if (to.standInAfterMinutes !== undefined)
      patch.standInAfterMinutes = to.standInAfterMinutes;
  }
  if (to.dailyListSend !== from.dailyListSend)
    patch.dailyListSend = to.dailyListSend;
  if (to.postsSchedule !== from.postsSchedule)
    patch.postsSchedule = to.postsSchedule;
  if (to.newDevice !== from.newDevice) patch.newDevice = to.newDevice;
  if (
    !fixed &&
    to.askAgainDays !== from.askAgainDays &&
    !askAgainError(to, fixed)
  )
    patch.askAgainDays = daysOf(to.askAgainDays);
  return patch;
}

const ROLE_KEY: Record<PeopleRole, string> = {
  everything: "admin.people.role.everything",
  run_the_day: "admin.people.role.runTheDay",
  see_money: "admin.people.role.seeMoney",
};
const ROLE_TONE: Record<PeopleRole, BadgeTone> = {
  everything: "attention",
  run_the_day: "neutral",
  see_money: "neutral",
};

const HEAD_ACTIONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
};
const PERSON: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const ROWS: CSSProperties = { display: "flex", flexDirection: "column" };
const PILLS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const WRAP_PILLS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};

/** Settings, People and access. */
export function PeopleScreen({
  vm,
  onChangeRole,
  onOpenRoles,
  onInvite,
  onSave,
  onUndo,
}: PeopleScreenProps) {
  const ids = useId();
  const fixed = vm.signingIn.fixed === true;
  const { draft, base, visible, saving, failure, edit, undo, save } =
    useSettingsDraft(vm, toDraft);
  const [changing, setChanging] = useState<string | null>(null);
  const askError = askAgainError(draft, fixed);
  const options = vm.standIn.options;

  const adminRows = vm.admins.map((admin) => {
    const open = changing === admin.id && !vm.readOnly;
    return {
      id: admin.id,
      cells: {
        person: (
          <span style={PERSON}>
            <Avatar initials={admin.initials} size={36} shape="square" />
            <span>
              <span style={NAME}>{admin.name}</span>
            </span>
          </span>
        ),
        can: open ? (
          // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw
          <div
            role="group"
            aria-label={t("admin.people.admins.changeRoleLabel", {
              name: admin.name,
            })}
            style={WRAP_PILLS}
          >
            {PEOPLE_ROLES.map((role) => (
              <ChoicePill
                key={role}
                surface="admin"
                selected={admin.role === role}
                onChange={() => {
                  setChanging(null);
                  if (role !== admin.role) onChangeRole?.(admin.id, role);
                }}
              >
                {t(ROLE_KEY[role])}
              </ChoicePill>
            ))}
          </div>
        ) : (
          <Badge inline tone={ROLE_TONE[admin.role]}>
            {t(ROLE_KEY[admin.role])}
          </Badge>
        ),
        lastIn: admin.lastIn,
        change: vm.readOnly ? (
          ""
        ) : (
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => setChanging(open ? null : admin.id)}
          >
            {open
              ? t("admin.people.admins.cancel")
              : t("admin.people.admins.change")}
            <VisuallyHidden>{admin.name}</VisuallyHidden>
          </Button>
        ),
      },
    };
  });

  // A server message with no field on this screen to sit under still has to be said.
  const unplaced = failure !== undefined;
  const blocked = askError !== undefined;

  return (
    <SettingsLayout
      active="people"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("admin.people.title")}
      after={
        visible && !vm.readOnly ? (
          <UnsavedBar
            saveBlocked={blocked}
            saving={saving}
            failed={unplaced}
            onUndo={() => {
              undo();
              onUndo?.();
            }}
            onSave={() => {
              const patch = patchOf(base, draft, fixed);
              void save(() =>
                Object.keys(patch).length > 0 ? onSave?.(patch) : undefined,
              );
            }}
          />
        ) : undefined
      }
    >
      <Card
        title={t("admin.people.admins.title")}
        action={
          <div style={HEAD_ACTIONS}>
            <Button
              size="admin-34"
              variant="secondary"
              href="#roles"
              onClick={(event) => {
                if (!isPlainLeftClick(event)) return;
                event.preventDefault();
                onOpenRoles?.();
              }}
            >
              {t("admin.people.admins.roles")}
            </Button>
            {vm.readOnly ? null : (
              <Button
                size="admin-34"
                variant="secondary"
                onClick={() => onInvite?.()}
              >
                {t("admin.people.admins.invite")}
              </Button>
            )}
          </div>
        }
      >
        {vm.error ? (
          <Notice surface="admin" tone="danger">
            {vm.error}
          </Notice>
        ) : null}
        <Table
          label={t("admin.people.admins.tableLabel")}
          columns={[
            { key: "person", header: t("admin.people.admins.person") },
            { key: "can", header: t("admin.people.admins.can") },
            { key: "lastIn", header: t("admin.people.admins.lastIn") },
            {
              key: "change",
              header: t("admin.people.admins.actions"),
              align: "right",
              hideHeader: true,
            },
          ]}
          rows={adminRows}
        />
      </Card>
      <Card title={t("admin.people.standIn.title")}>
        <div style={ROWS}>
          <SettingRow label={t("admin.people.standIn.label")}>
            {options ? (
              // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw
              <div
                role="group"
                aria-label={t("admin.people.standIn.label")}
                style={WRAP_PILLS}
              >
                {[
                  { id: "", name: t("admin.people.standIn.nobody") },
                  ...options,
                ].map((option) => (
                  <ChoicePill
                    key={option.id || "nobody"}
                    surface="admin"
                    selected={draft.standInId === option.id}
                    onChange={() =>
                      edit((d) => ({ ...d, standInId: option.id }))
                    }
                  >
                    {option.name}
                  </ChoicePill>
                ))}
              </div>
            ) : (
              <span style={VALUE}>
                {vm.standIn.name || t("admin.people.standIn.nobody")}
              </span>
            )}
          </SettingRow>
          <SettingRow
            label={t("admin.people.standIn.dailyList", {
              time: vm.dailyListTime,
            })}
          >
            {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
            <div role="group" style={PILLS}>
              <ChoicePill
                surface="admin"
                selected={draft.dailyListSend}
                onChange={() => edit((d) => ({ ...d, dailyListSend: true }))}
              >
                {t("admin.people.standIn.sendIt")}
              </ChoicePill>
              <ChoicePill
                surface="admin"
                selected={!draft.dailyListSend}
                onChange={() => edit((d) => ({ ...d, dailyListSend: false }))}
              >
                {t("admin.people.standIn.holdIt")}
              </ChoicePill>
            </div>
          </SettingRow>
          <SettingRow
            label={t("admin.people.standIn.posts", { when: vm.postsWhen })}
          >
            {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
            <div role="group" style={PILLS}>
              <ChoicePill
                surface="admin"
                selected={draft.postsSchedule}
                onChange={() => edit((d) => ({ ...d, postsSchedule: true }))}
              >
                {t("admin.people.standIn.scheduleThem")}
              </ChoicePill>
              <ChoicePill
                surface="admin"
                selected={!draft.postsSchedule}
                onChange={() => edit((d) => ({ ...d, postsSchedule: false }))}
              >
                {t("admin.people.standIn.holdThem")}
              </ChoicePill>
            </div>
          </SettingRow>
          <SettingRow label={t("admin.people.standIn.money")}>
            <span style={VALUE}>
              {vm.moneyWaits === false
                ? t("admin.people.standIn.nobody")
                : t("admin.people.standIn.you")}
            </span>
          </SettingRow>
        </div>
        {vm.standIn.id && vm.standIn.canApprove === false ? (
          <Notice surface="admin" tone="danger">
            {t("admin.people.standIn.cannotApprove")}
          </Notice>
        ) : null}
      </Card>
      <Card title={t("admin.people.signingIn.title")}>
        <div style={ROWS}>
          <SettingRow
            labelId={`${ids}-link`}
            label={t("admin.people.signingIn.link")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-link`}
              checked={vm.signingIn.link}
              readOnly
              onChange={() => undefined}
            />
          </SettingRow>
          <SettingRow label={t("admin.people.signingIn.askAgain")}>
            <WithUnit unit={t("admin.people.signingIn.days")}>
              <NumberField
                ariaLabel={t("admin.people.signingIn.askAgainAria")}
                value={draft.askAgainDays}
                readOnly={fixed}
                error={askError}
                onChange={(value) =>
                  edit((d) => ({ ...d, askAgainDays: value }))
                }
              />
            </WithUnit>
          </SettingRow>
          <SettingRow
            labelId={`${ids}-device`}
            label={t("admin.people.signingIn.newDevice")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-device`}
              checked={draft.newDevice}
              onChange={(checked) =>
                edit((d) => ({ ...d, newDevice: checked }))
              }
            />
          </SettingRow>
        </div>
      </Card>
    </SettingsLayout>
  );
}
