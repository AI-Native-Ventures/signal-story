import { t } from "@signal-story/i18n";
import {
  Avatar,
  Badge,
  Button,
  Card,
  ChoicePill,
  NumberField,
  Notice,
  SettingRow,
  SettingsLayout,
  Table,
  TextField,
  VisuallyHidden,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { ProfilePatch, ProfileVm } from "./Profile.vm.ts";
import { UnsavedBar } from "./UnsavedBar.tsx";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/Profile: Settings, My profile. Who the admin is, how they want to be told, and where they are signed in. Library
// components throughout; the frame is the library's SettingsLayout. Name, cell number and the three notices are the page's
// batch (the unsaved bar); signing a device out is its own action.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type ProfileScreenProps = {
  vm: ProfileVm;
  onChangePhoto?: () => void;
  onRemovePhoto?: () => void;
  /** Called once with everything changed since the last save, when Save changes is pressed and no field shows an error. */
  onSave?: (patch: ProfilePatch) => Promise<void> | void;
  onUndo?: () => void;
  /** "Sign out" on another device. */
  onSignOutDevice?: (deviceId: string) => void;
  /** "Sign out everywhere": every device, this one included. */
  onSignOutEverywhere?: () => void;
};

type Draft = {
  name: string;
  cell: string;
  needsPerson: boolean;
  agentStops: boolean;
  paymentRun: boolean;
};

const toDraft = (vm: ProfileVm): Draft => ({
  name: vm.name,
  cell: vm.cell,
  needsPerson: vm.notices.needsPerson,
  agentStops: vm.notices.agentStops,
  paymentRun: vm.notices.paymentRun,
});

// The same checks the relay makes (crates/buzz-relay/src/ss/admins.rs): a name of 1 to 100 characters, and a cell number of
// digits, spaces and + - ( ) up to 32 characters, or none.
const CELL = /^[0-9 +\-()]*$/;
type Errors = { name?: string; cell?: string };

/** The checks run on what the person changed, so a value the page was given is never marked wrong before they touch it. */
function errorsOf(draft: Draft, base: Draft): Errors {
  const errors: Errors = {};
  const name = draft.name.trim();
  if (draft.name !== base.name && (name.length === 0 || [...name].length > 100))
    errors.name = t("admin.profile.errors.nameInvalid");
  const cell = draft.cell.trim();
  if (draft.cell !== base.cell && ([...cell].length > 32 || !CELL.test(cell)))
    errors.cell = t("admin.profile.errors.cellInvalid");
  return errors;
}

function patchOf(from: Draft, to: Draft): ProfilePatch {
  const patch: ProfilePatch = {};
  const errors = errorsOf(to, from);
  if (to.name !== from.name && !errors.name) patch.name = to.name.trim();
  if (to.cell !== from.cell && !errors.cell)
    patch.cell = to.cell.trim() === "" ? null : to.cell.trim();
  const notices: NonNullable<ProfilePatch["notices"]> = {};
  if (to.needsPerson !== from.needsPerson) notices.needsPerson = to.needsPerson;
  if (to.agentStops !== from.agentStops) notices.agentStops = to.agentStops;
  if (to.paymentRun !== from.paymentRun) notices.paymentRun = to.paymentRun;
  if (Object.keys(notices).length > 0) patch.notices = notices;
  return patch;
}

const WHO: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-20)",
};
const WHO_TEXT: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const WHO_NAME: CSSProperties = {
  fontSize: "var(--ss-type-title-md-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const ACTIONS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const FIELDS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-14)",
};
const FIELD: CSSProperties = { flex: "1 1 240px", minWidth: 0 };
const ROWS: CSSProperties = { display: "flex", flexDirection: "column" };
const PILLS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const DEVICE_NAME: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};

const NOTICE_ROWS = [
  ["needsPerson", "admin.profile.notices.needsPerson"],
  ["agentStops", "admin.profile.notices.agentStops"],
  ["paymentRun", "admin.profile.notices.paymentRun"],
] as const;

/** Settings, My profile. */
export function ProfileScreen({
  vm,
  onChangePhoto,
  onRemovePhoto,
  onSave,
  onUndo,
  onSignOutDevice,
  onSignOutEverywhere,
}: ProfileScreenProps) {
  const { draft, base, visible, saving, failure, edit, undo, save } =
    useSettingsDraft(vm, toDraft);
  const errors = errorsOf(draft, base);
  const photoOff = vm.photoEditable === false;

  const deviceRows = vm.devices.map((device) => ({
    id: device.id,
    cells: {
      name: <span style={DEVICE_NAME}>{device.name}</span>,
      city: device.city,
      lastUsed: device.lastUsed,
      action: device.current ? (
        <Badge inline tone="success">
          {t("admin.profile.devices.thisOne")}
        </Badge>
      ) : (
        <Button
          size="admin-34"
          variant="secondary"
          onClick={() => onSignOutDevice?.(device.id)}
        >
          {t("admin.profile.devices.signOut")}
          <VisuallyHidden>{device.name}</VisuallyHidden>
        </Button>
      ),
    },
  }));

  return (
    <SettingsLayout
      active="profile"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("admin.profile.title")}
      after={
        visible ? (
          <UnsavedBar
            saveBlocked={Boolean(errors.name || errors.cell)}
            saving={saving}
            failed={failure !== undefined}
            onUndo={() => {
              undo();
              onUndo?.();
            }}
            onSave={() => {
              const patch = patchOf(base, draft);
              void save(() =>
                Object.keys(patch).length > 0 ? onSave?.(patch) : undefined,
              );
            }}
          />
        ) : undefined
      }
    >
      <Card>
        <div style={WHO}>
          <Avatar initials={vm.initials} size={88} tone="peach" />
          <div style={WHO_TEXT}>
            <span style={WHO_NAME}>{vm.name}</span>
            <div style={ACTIONS}>
              <Button
                size="admin-34"
                variant="secondary"
                disabled={photoOff}
                onClick={() => onChangePhoto?.()}
              >
                {t("admin.profile.changePhoto")}
              </Button>
              <Button
                size="admin-34"
                variant="secondary"
                disabled={photoOff}
                onClick={() => onRemovePhoto?.()}
              >
                {t("admin.profile.removePhoto")}
              </Button>
            </div>
          </div>
        </div>
        <div style={FIELDS}>
          <div style={FIELD}>
            <TextField
              label={t("admin.profile.name")}
              value={draft.name}
              error={errors.name ?? failure?.fields.name}
              onChange={(value) =>
                edit((d) => ({ ...d, name: value }), ["name"])
              }
            />
          </div>
          <div style={FIELD}>
            <TextField
              label={t("admin.profile.email")}
              type="email"
              value={vm.email}
              disabled={vm.emailLocked}
              onChange={() => undefined}
            />
          </div>
          <div style={FIELD}>
            <TextField
              label={t("admin.profile.cell")}
              type="tel"
              value={draft.cell}
              error={errors.cell ?? failure?.fields.cell}
              onChange={(value) =>
                edit((d) => ({ ...d, cell: value }), ["cell"])
              }
            />
          </div>
        </div>
      </Card>
      <Card title={t("admin.profile.notices.title")}>
        <div style={ROWS}>
          {NOTICE_ROWS.map(([key, label]) => (
            <SettingRow key={key} label={t(label)}>
              {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
              <div role="group" aria-label={t(label)} style={PILLS}>
                <ChoicePill
                  surface="admin"
                  selected={draft[key]}
                  onChange={() => edit((d) => ({ ...d, [key]: true }))}
                >
                  {t("admin.profile.notices.both")}
                </ChoicePill>
                <ChoicePill
                  surface="admin"
                  selected={!draft[key]}
                  onChange={() => edit((d) => ({ ...d, [key]: false }))}
                >
                  {t("admin.profile.notices.appOnly")}
                </ChoicePill>
              </div>
            </SettingRow>
          ))}
          <SettingRow label={t("admin.profile.notices.summary")}>
            <NumberField
              ariaLabel={t("admin.profile.notices.summaryAria")}
              value={vm.dailySummaryAt}
              readOnly={vm.dailySummaryLocked}
              inputMode="text"
              onChange={() => undefined}
            />
          </SettingRow>
        </div>
      </Card>
      <Card
        title={t("admin.profile.devices.title")}
        action={
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onSignOutEverywhere?.()}
          >
            {t("admin.profile.devices.signOutEverywhere")}
          </Button>
        }
      >
        {vm.error ? (
          <Notice surface="admin" tone="danger">
            {vm.error}
          </Notice>
        ) : null}
        <Table
          label={t("admin.profile.devices.tableLabel")}
          columns={[
            { key: "name", header: t("admin.profile.devices.device") },
            {
              key: "city",
              header: t("admin.profile.devices.city"),
              hideHeader: true,
            },
            { key: "lastUsed", header: t("admin.profile.devices.lastUsed") },
            {
              key: "action",
              header: t("admin.profile.devices.actions"),
              align: "right",
              hideHeader: true,
            },
          ]}
          rows={deviceRows}
        />
      </Card>
    </SettingsLayout>
  );
}
