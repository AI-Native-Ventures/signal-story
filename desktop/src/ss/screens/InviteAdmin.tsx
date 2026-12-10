import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminScrimShell,
  Button,
  ChoicePill,
  ModalSurface,
  NumberField,
  SettingRow,
  Switch,
  TextField,
  WithUnit,
  isPlainLeftClick,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import {
  INVITE_ROLES,
  type InviteAdminDraft,
  type InviteAdminVm,
  type InviteRole,
  canSend,
  parseDays,
} from "./InviteAdmin.vm.ts";
import { useSyncedState } from "./useSyncedState.ts";

// admin/InviteAdmin: the "Invite a person" dialog over the admin page, drawn like NewCampaign: the nav beside the
// solid scrim (AdminScrimShell) with the library's admin ModalSurface on it. The rows are the library's SettingRow
// with a Switch or a NumberField; the role pills are ChoicePills. Text has no library component yet, so it takes the
// type tokens.
const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-14)",
};
const CELL: CSSProperties = { flex: "1 1 240px", minWidth: 0 };
const GROUP: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const PILLS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};

export type InviteAdminScreenProps = {
  vm: InviteAdminVm;
  /** "Send the invite" was pressed with an email that looks like one. */
  onSubmit?: (draft: InviteAdminDraft) => void;
  /** Cancel was clicked with a plain left click. Without it the link goes to `#cancel`. */
  onCancel?: () => void;
};

const ROLE_LABEL: Record<InviteRole, string> = {
  everything: "inviteAdmin.role.everything",
  run_the_day: "inviteAdmin.role.runTheDay",
  see_money: "inviteAdmin.role.seeMoney",
};

/** The Invite a person dialog. "Send the invite" stays disabled until there is a name and the email looks like an email. */
export function InviteAdminScreen({
  vm,
  onSubmit,
  onCancel,
}: InviteAdminScreenProps) {
  // Every field starts from the view model and follows it when it changes (useSyncedState).
  const [name, setName] = useSyncedState(vm.name);
  const [email, setEmail] = useSyncedState(vm.email);
  const [role, setRole] = useSyncedState(vm.role);
  const [days, setDays] = useSyncedState(vm.expireDays);
  const ids = useId();
  const rolesId = `${ids}-roles`;

  const draft: InviteAdminDraft = {
    name,
    email,
    role,
    expireDays: days,
  };
  const ready = canSend(draft);
  // The switches show what the picked role allows and cannot be changed: permissions come only from the role.
  const allowed = vm.rolePermissions[role];

  return (
    <AdminScrimShell
      minHeight={760}
      nav={<AdminNav active="settings" counts={{ needs: vm.needsCount }} />}
    >
      <ModalSurface
        surface="admin"
        eyebrow={t("inviteAdmin.eyebrow")}
        title={t("inviteAdmin.title")}
        footer={
          <>
            <Button
              size="admin-34"
              variant="secondary"
              href="#cancel"
              onClick={(event) => {
                if (!onCancel || !isPlainLeftClick(event)) return;
                event.preventDefault();
                onCancel();
              }}
            >
              {t("inviteAdmin.cancel")}
            </Button>
            <Button
              size="admin-40"
              disabled={!ready}
              onClick={() => {
                if (ready) onSubmit?.(draft);
              }}
            >
              {t("inviteAdmin.send")}
            </Button>
          </>
        }
      >
        <div style={ROW}>
          <div style={CELL}>
            <TextField
              label={t("inviteAdmin.name")}
              value={name}
              onChange={setName}
              error={vm.nameError}
            />
          </div>
          <div style={CELL}>
            <TextField
              label={t("inviteAdmin.email")}
              type="email"
              autoComplete="off"
              value={email}
              onChange={setEmail}
              error={vm.emailError}
            />
          </div>
        </div>
        {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
        <div style={GROUP} role="group" aria-labelledby={rolesId}>
          <span id={rolesId} style={LABEL}>
            {t("inviteAdmin.theyCan")}
          </span>
          <div style={PILLS}>
            {INVITE_ROLES.map((option) => (
              <ChoicePill
                key={option}
                surface="admin"
                selected={role === option}
                onChange={(on) => {
                  if (on) setRole(option);
                }}
              >
                {t(ROLE_LABEL[option])}
              </ChoicePill>
            ))}
          </div>
        </div>
        <div>
          <SettingRow
            labelId={`${ids}-approve`}
            label={t("inviteAdmin.approveDaily")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-approve`}
              checked={allowed.approveDailyList}
              readOnly
              onChange={() => {}}
            />
          </SettingRow>
          <SettingRow
            labelId={`${ids}-instructions`}
            label={t("inviteAdmin.changeInstructions")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-instructions`}
              checked={allowed.changeInstructions}
              readOnly
              onChange={() => {}}
            />
          </SettingRow>
          <SettingRow label={t("inviteAdmin.expires")}>
            <WithUnit unit={t("inviteAdmin.days")}>
              <NumberField
                ariaLabel={t("inviteAdmin.expiresValue")}
                value={days}
                error={
                  parseDays(days) === null
                    ? t("inviteAdmin.daysError")
                    : undefined
                }
                onChange={setDays}
              />
            </WithUnit>
          </SettingRow>
        </div>
      </ModalSurface>
    </AdminScrimShell>
  );
}
