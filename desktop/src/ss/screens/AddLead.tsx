import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminScrimShell,
  Button,
  isPlainLeftClick,
  ModalSurface,
  TextField,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import type { AddLeadDraft, AddLeadVm } from "./AddLead.vm.ts";

// admin/AddLead: the Add a lead dialog drawn over the Leads page, which the board shows as the nav beside a solid scrim.
// The nav, the page behind the dialog (AdminScrimShell, 760 high at least) and the dialog are library components. The
// duplicate notice is built here from tokens: the library Notice names its tone in words that sit in the text, which the harness copy check reads as extra words. Coordinator ruling R37: the copy
// check is being fixed (S1), then one sweep swaps every screen's local notice back to the library Notice.

export type AddLeadScreenProps = {
  vm: AddLeadVm;
  /** Add lead was pressed with a business that is not yet in Leads. */
  onSubmit?: (draft: AddLeadDraft) => void;
  /** "Open the existing record" was pressed. */
  onOpenExisting?: (id: string) => void;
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
const LABEL: CSSProperties = {
  marginBottom: "var(--ss-space-6)",
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const NOTE: CSSProperties = {
  fontWeight: "var(--ss-type-admin-body-weight)",
  color: "var(--ss-color-muted)",
};
const NOTICE: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-12) var(--ss-space-14)",
  borderRadius: "var(--ss-radius-12)",
  background: "var(--ss-color-accent-tint)",
  border: "var(--ss-border-attention-tint)",
  fontSize: "var(--ss-type-admin-meta-size)",
  fontWeight: "var(--ss-type-admin-meta-strong-weight)",
};
const OPEN: CSSProperties = {
  fontSize: "var(--ss-type-admin-body-size)",
  fontWeight: "var(--ss-type-admin-body-weight)",
  color: "var(--ss-color-ink)",
};

const FIELD_ORDER: readonly (readonly [keyof AddLeadDraft, boolean])[] = [
  ["businessName", false],
  ["contactName", false],
  ["whatsapp", false],
  ["email", true],
  ["website", true],
  ["industry", false],
  ["location", false],
];

/** One form field: the board's label can carry a muted "Optional", which the library label (a plain string) cannot. */
function Field({
  name,
  optional,
  value,
  onChange,
}: {
  name: keyof AddLeadDraft;
  optional: boolean;
  value: string;
  onChange: (value: string) => void;
}) {
  const id = useId();
  return (
    <div style={FIELD}>
      <label htmlFor={id} style={LABEL}>
        {t(`addLead.fields.${name}`)}
        {optional ? (
          <>
            {" "}
            <span style={NOTE}>{t("addLead.optional")}</span>
          </>
        ) : null}
      </label>
      <TextField id={id} value={value} onChange={onChange} />
    </div>
  );
}

/** The Add lead dialog: seven fields, and a notice that stops the add when the business is already in Leads. */
export function AddLeadScreen({
  vm,
  onSubmit,
  onOpenExisting,
  onCancel,
}: AddLeadScreenProps) {
  // What is typed shows at once; when the VM's draft changes (a refetch, a reset) it replaces what was typed.
  const [draft, setDraft] = useState(vm.draft);
  const incoming = JSON.stringify(vm.draft);
  const [seenDraft, setSeenDraft] = useState(incoming);
  if (incoming !== seenDraft) {
    setSeenDraft(incoming);
    setDraft(vm.draft);
  }
  const duplicate = vm.duplicate;
  return (
    <AdminScrimShell
      minHeight={760}
      nav={<AdminNav active="leads" counts={{ needs: vm.needsAPerson }} />}
    >
      <ModalSurface
        surface="admin"
        eyebrow={t("addLead.eyebrow")}
        title={t("addLead.title")}
        footer={
          <>
            <Button
              size="admin-34"
              variant="secondary"
              href="#leads"
              onClick={(event) => {
                if (!isPlainLeftClick(event)) return;
                event.preventDefault();
                onCancel?.();
              }}
            >
              {t("addLead.cancel")}
            </Button>
            <Button
              size="admin-40"
              disabled={duplicate !== undefined}
              onClick={() => onSubmit?.(draft)}
            >
              {t("addLead.submit")}
            </Button>
          </>
        }
      >
        <div style={FIELDS}>
          {FIELD_ORDER.map(([name, optional]) => (
            <Field
              key={name}
              name={name}
              optional={optional}
              value={draft[name]}
              onChange={(value) => setDraft({ ...draft, [name]: value })}
            />
          ))}
        </div>
        {vm.error ? (
          <div role="alert" style={NOTICE}>
            <span>{vm.error}</span>
          </div>
        ) : null}
        {duplicate ? (
          <div role="status" style={NOTICE}>
            <span>{t("addLead.duplicate.notice")}</span>
            <a
              href={`#lead/${duplicate.id}`}
              style={OPEN}
              onClick={(event) => {
                if (!isPlainLeftClick(event)) return;
                event.preventDefault();
                onOpenExisting?.(duplicate.id);
              }}
            >
              {t("addLead.duplicate.open")}
            </a>
          </div>
        ) : null}
      </ModalSurface>
    </AdminScrimShell>
  );
}
