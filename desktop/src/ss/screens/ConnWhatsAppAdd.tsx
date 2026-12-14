import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminScrimShell,
  Button,
  CheckList,
  ChoicePill,
  ModalSurface,
  StepMarker,
  TextField,
  isPlainLeftClick,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import {
  type CodeMethod,
  type ConnWhatsAppAddVm,
  type VerifyDraft,
  canSendCode,
} from "./ConnWhatsAppAdd.vm.ts";
import { useSyncedState } from "./useSyncedState.ts";

// admin/ConnWhatsAppAdd: the "Add a WhatsApp number" dialog over the Connections page, at its "Verify the number" step.
// Drawn like InviteAdmin: the nav beside the solid scrim (AdminScrimShell) with the library's admin ModalSurface on it.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const STEPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const STEP: CSSProperties = {
  flex: "1 1 120px",
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
  margin: 0,
  padding: 0,
  listStyle: "none",
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
};
const STEP_TODO: CSSProperties = { color: "var(--ss-color-muted)" };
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
const PILLS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const LIST: CSSProperties = { margin: 0, padding: 0 };

export type ConnWhatsAppAddScreenProps = {
  vm: ConnWhatsAppAddVm;
  /** "Send the code" was pressed with a number and a name that can be used. */
  onSendCode?: (draft: VerifyDraft) => void;
  /** Back was clicked with a plain left click. Without it the link goes to `#back`. */
  onBack?: () => void;
};

const METHODS: readonly CodeMethod[] = ["sms", "call"];

/** The Add a WhatsApp number dialog, at "Verify the number". */
export function ConnWhatsAppAddScreen({
  vm,
  onSendCode,
  onBack,
}: ConnWhatsAppAddScreenProps) {
  // Every field starts from the view model and follows it when it changes (useSyncedState).
  const [number, setNumber] = useSyncedState(vm.number);
  const [name, setName] = useSyncedState(vm.name);
  const [method, setMethod] = useSyncedState(vm.method);
  const [tried, setTried] = useState(false);
  const ids = useId();
  const draft: VerifyDraft = { number, name, method };
  const ready = canSendCode(draft);
  // The refusal the relay sent wins; a number that cannot be right says so only after the button was pressed.
  const numberError =
    vm.numberError ??
    (tried && !canSendCode({ ...draft, name: "x" })
      ? t("connWhatsappAdd.numberError")
      : undefined);
  const nameError =
    tried && name.trim().length === 0
      ? t("connWhatsappAdd.nameError")
      : undefined;

  return (
    <AdminScrimShell
      minHeight={800}
      nav={<AdminNav active="settings" counts={{ needs: vm.needsCount }} />}
    >
      <ModalSurface
        surface="admin"
        style={{ maxWidth: 680 }}
        eyebrow={t("connWhatsappAdd.eyebrow")}
        title={t("connWhatsappAdd.title")}
        footer={
          <>
            <Button
              size="admin-34"
              variant="secondary"
              href="#back"
              onClick={(event) => {
                if (!onBack || !isPlainLeftClick(event)) return;
                event.preventDefault();
                onBack();
              }}
            >
              {t("connWhatsappAdd.back")}
            </Button>
            <Button
              size="admin-40"
              onClick={() => {
                setTried(true);
                if (ready) onSendCode?.(draft);
              }}
            >
              {t("connWhatsappAdd.sendCode")}
            </Button>
          </>
        }
      >
        <ol
          style={{ ...STEPS, ...LIST }}
          aria-label={t("connWhatsappAdd.steps")}
        >
          {vm.steps.map((step, index) => (
            <li
              key={step.id}
              style={{ ...STEP, ...(step.state === "todo" ? STEP_TODO : {}) }}
              aria-current={step.state === "current" ? "step" : undefined}
            >
              <StepMarker state={step.state} n={index + 1} surface="wizard" />
              {step.label}
            </li>
          ))}
        </ol>
        <div style={ROW}>
          <div style={CELL}>
            <TextField
              label={t("connWhatsappAdd.number")}
              type="tel"
              autoComplete="off"
              placeholder={t("connWhatsappAdd.numberPlaceholder")}
              value={number}
              onChange={setNumber}
              error={numberError}
            />
          </div>
          <div style={CELL}>
            <TextField
              label={t("connWhatsappAdd.name")}
              autoComplete="off"
              value={name}
              onChange={setName}
              error={nameError}
            />
          </div>
        </div>
        {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
        <div style={GROUP} role="group" aria-labelledby={`${ids}-method`}>
          <span id={`${ids}-method`} style={LABEL}>
            {t("connWhatsappAdd.sendBy")}
          </span>
          <div style={PILLS}>
            {METHODS.map((option) => (
              <ChoicePill
                key={option}
                surface="admin"
                selected={method === option}
                onChange={(on) => {
                  if (on) setMethod(option);
                }}
              >
                {t(`connWhatsappAdd.method.${option}`)}
              </ChoicePill>
            ))}
          </div>
        </div>
        <CheckList items={vm.checks} />
        {vm.webhookUrl ? (
          <TextField
            label={t("connWhatsappAdd.webhook")}
            value={vm.webhookUrl}
            onChange={() => undefined}
            disabled
          />
        ) : null}
      </ModalSurface>
    </AdminScrimShell>
  );
}
