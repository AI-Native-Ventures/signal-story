import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminScrimShell,
  Button,
  HairlineRow,
  isPlainLeftClick,
  ModalSurface,
  Notice,
  Switch,
  TextField,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { useSyncedState } from "../shared/useSyncedState.ts";
import { canSend, type InviteDraft, type InviteVm } from "./Invite.vm.ts";

// admin/Invite: the Invite an entrepreneur dialog, drawn as the board draws it: the nav beside a solid scrim with the dialog on
// it. A name and a WhatsApp number are needed; the area and the two switches (both off) are not. What is typed shows at once
// and starts again from the model when the model's draft changes. Sending is once at a time and the dialog stays open when it
// fails. The apply link can be copied without sending anything.

export type InviteScreenProps = {
  vm: InviteVm;
  /** Send invite on WhatsApp was pressed with a name and a number. Sent once until it settles. */
  onSend?: (draft: InviteDraft) => Promise<void> | void;
  /** Copy link was pressed. The caller does the copy. Sent once until it settles. */
  onCopyLink?: () => Promise<void> | void;
  onCancel?: () => void;
};

const FIELDS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-14)",
};
const FIELD: CSSProperties = {
  flex: "1 1 240px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const SWITCHES: CSSProperties = { display: "flex", flexDirection: "column" };
const SWITCH_LABEL: CSSProperties = {
  flex: "1 1 260px",
  fontSize: "var(--ss-type-admin-body-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const LINK: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-12) var(--ss-space-14)",
  borderRadius: "var(--ss-radius-12)",
  background: "var(--ss-color-fill)",
};
const LINK_TEXT: CSSProperties = { display: "flex", flexDirection: "column" };
const LINK_NOTE: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  color: "var(--ss-color-muted)",
};
const LINK_URL: CSSProperties = {
  fontSize: "var(--ss-type-admin-body-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};

function SwitchRow({
  label,
  checked,
  ruled,
  onChange,
}: {
  label: string;
  checked: boolean;
  ruled: boolean;
  onChange: (checked: boolean) => void;
}) {
  const id = useId();
  return (
    <HairlineRow surface="admin" wrap ruled={ruled}>
      <span id={id} style={SWITCH_LABEL}>
        {label}
      </span>
      <Switch
        surface="admin"
        labelledBy={id}
        checked={checked}
        onChange={onChange}
      />
    </HairlineRow>
  );
}

/** The Invite an entrepreneur dialog. */
export function InviteScreen({
  vm,
  onSend,
  onCopyLink,
  onCancel,
}: InviteScreenProps) {
  const [draft, setDraft] = useSyncedState(
    vm.draft,
    (a, b) => JSON.stringify(a) === JSON.stringify(b),
  );
  const [copied, setCopied] = useState(false);
  const send = useGuardedAction(async () => {
    await onSend?.(draft);
  }, "Send invite");
  const copy = useGuardedAction(async () => {
    setCopied(false);
    await onCopyLink?.();
    setCopied(true);
  }, "Copy link");
  const set = <K extends keyof InviteDraft>(key: K, value: InviteDraft[K]) =>
    setDraft({ ...draft, [key]: value });

  return (
    <AdminScrimShell
      minHeight={760}
      nav={
        <AdminNav active="entrepreneurs" counts={{ needs: vm.needsCount }} />
      }
    >
      <ModalSurface
        surface="admin"
        eyebrow={t("p5.invite.eyebrow")}
        title={t("p5.invite.title")}
        footer={
          <>
            <Button
              size="admin-34"
              variant="secondary"
              href="#entrepreneurs/applications"
              onClick={(event) => {
                if (!onCancel || !isPlainLeftClick(event)) return;
                event.preventDefault();
                onCancel();
              }}
            >
              {t("p5.invite.cancel")}
            </Button>
            <Button
              size="admin-40"
              loading={send.pending}
              disabled={!canSend(draft)}
              onClick={() => send.run()}
            >
              {t("p5.invite.send")}
            </Button>
          </>
        }
      >
        <div style={FIELDS}>
          <div style={FIELD}>
            <TextField
              label={t("p5.invite.name")}
              value={draft.name}
              onChange={(value) => set("name", value)}
            />
          </div>
          <div style={FIELD}>
            <TextField
              label={t("p5.invite.whatsapp")}
              type="tel"
              value={draft.whatsapp}
              onChange={(value) => set("whatsapp", value)}
            />
          </div>
          <div style={FIELD}>
            <TextField
              label={t("p5.invite.area")}
              value={draft.area}
              onChange={(value) => set("area", value)}
            />
          </div>
        </div>
        <div style={SWITCHES}>
          <SwitchRow
            label={t("p5.invite.skipVoice")}
            checked={draft.skipVoiceNote}
            ruled
            onChange={(value) => set("skipVoiceNote", value)}
          />
          <SwitchRow
            label={t("p5.invite.skipWaiting")}
            checked={draft.skipWaitingList}
            ruled
            onChange={(value) => set("skipWaitingList", value)}
          />
        </div>
        <div style={LINK}>
          <span style={LINK_TEXT}>
            <span style={LINK_NOTE}>{t("p5.invite.applyPage")}</span>
            <span style={LINK_URL}>{vm.applyLink}</span>
          </span>
          <Button
            size="admin-34"
            variant="secondary"
            loading={copy.pending}
            onClick={() => copy.run()}
          >
            {copied && !copy.failed
              ? t("p5.invite.copied")
              : t("p5.invite.copyLink")}
          </Button>
        </div>
        {send.failed ? (
          <Notice surface="admin" tone="danger">
            {t("p5.invite.failed")}
          </Notice>
        ) : null}
        {copy.failed ? (
          <Notice surface="admin" tone="danger">
            {t("p5.invite.copyFailed")}
          </Notice>
        ) : null}
      </ModalSurface>
    </AdminScrimShell>
  );
}
