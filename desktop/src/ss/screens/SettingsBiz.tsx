import { t } from "@signal-story/i18n";
import {
  Card,
  NumberField,
  SettingRow,
  SettingsLayout,
  Switch,
  TextField,
  WithUnit,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import type { SettingsBizPatch, SettingsBizVm } from "./SettingsBiz.vm.ts";
import { SettingsSaveArea } from "./SettingsSaveArea.tsx";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/SettingsBiz: what is printed on every invoice, VAT, and the numbers the next invoice and credit note get.
// Library components throughout; the frame is the library's SettingsLayout.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SettingsBizScreenProps = {
  vm: SettingsBizVm;
  /**
   * Called once with everything changed since the last save, keyed by setting key (`business.trading_name`: "Signal
   * Story"), when Save is clicked and no field shows an error. The bar and the edits stay until the promise resolves.
   * Reject with a `SettingsSaveError` to show the server's message under each field it names (the server's own rule
   * `number_used` arrives as the message for `business.next_invoice_number`), with an error that has `status: 403` to show
   * the "not allowed" banner, or with anything else for "Your changes were not saved. Try again." in the bar.
   */
  onSave?: (patch: SettingsBizPatch) => Promise<void> | void;
  onUndo?: () => void;
};

/**
 * The saved settings, as the person edits them. The two numbers are what the person typed, as the invoice shows them
 * ("INV-000143"), or undefined for "not touched": then the field shows the model's number, whatever it moves to. They are
 * kept out of the keyed draft because an invoice issued while the page is open moves them, and that must not replace
 * what else was typed.
 */
type Draft = {
  tradingName: string;
  company: string;
  registrationNumber: string;
  address: string;
  email: string;
  vat: boolean;
  nextInvoice: string | undefined;
  nextCreditNote: string | undefined;
};

const INVOICE_PREFIX = "INV-";
const CREDIT_NOTE_PREFIX = "CN-";
const sequenceText = (prefix: string, n: number) =>
  `${prefix}${String(n).padStart(6, "0")}`;

const toDraft = (vm: SettingsBizVm): Draft => ({
  tradingName: vm.tradingName,
  company: vm.company,
  registrationNumber: vm.registrationNumber,
  address: vm.address,
  email: vm.email,
  vat: vm.vat,
  nextInvoice: undefined,
  nextCreditNote: undefined,
});

/** What the number field shows: what was typed, else the model's number. */
const shownInvoice = (draft: Draft, vm: SettingsBizVm) =>
  draft.nextInvoice ?? sequenceText(INVOICE_PREFIX, vm.nextInvoiceNumber);
const shownCreditNote = (draft: Draft, vm: SettingsBizVm) =>
  draft.nextCreditNote ??
  sequenceText(CREDIT_NOTE_PREFIX, vm.nextCreditNoteNumber);

/** Typing the number the model already has is not a change. */
function comparableOf(vm: SettingsBizVm) {
  return (draft: Draft) => ({
    ...draft,
    nextInvoice:
      sequenceOf(draft.nextInvoice ?? "", INVOICE_PREFIX) ===
        vm.nextInvoiceNumber || draft.nextInvoice === undefined
        ? undefined
        : draft.nextInvoice,
    nextCreditNote:
      sequenceOf(draft.nextCreditNote ?? "", CREDIT_NOTE_PREFIX) ===
        vm.nextCreditNoteNumber || draft.nextCreditNote === undefined
        ? undefined
        : draft.nextCreditNote,
  });
}

/** "INV-000143" as 143. Six digits after the prefix, in either case. */
function sequenceOf(text: string, prefix: string): number | undefined {
  const typed = text.trim();
  if (!typed.toUpperCase().startsWith(prefix)) return undefined;
  const digits = typed.slice(prefix.length);
  return /^\d{6}$/.test(digits) ? Number(digits) : undefined;
}

const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

const KEYS = {
  tradingName: "business.trading_name",
  company: "business.company",
  registrationNumber: "business.number",
  address: "business.address",
  email: "business.email",
  vat: "business.vat",
  nextInvoice: "business.next_invoice_number",
  nextCreditNote: "business.next_credit_note_number",
} as const;

/**
 * The message under each field that fails the checks, by field. The next numbers must be above the highest already issued
 * (the server's rule `number_used`, said here before it is sent).
 */
function errorsOf(draft: Draft, vm: SettingsBizVm) {
  const errors: Partial<Record<keyof Draft, string>> = {};
  if (draft.tradingName.trim() === "")
    errors.tradingName = t("settingsBiz.errors.tradingName");
  const email = draft.email.trim();
  if (email !== "" && !EMAIL.test(email))
    errors.email = t("settingsBiz.errors.email");
  const invoice = sequenceOf(shownInvoice(draft, vm), INVOICE_PREFIX);
  if (invoice === undefined)
    errors.nextInvoice = t("settingsBiz.errors.invoiceShape");
  else if (invoice <= vm.highestInvoiceIssued)
    errors.nextInvoice = t("settingsBiz.errors.numberUsed", {
      lowest: sequenceText(INVOICE_PREFIX, vm.highestInvoiceIssued + 1),
    });
  const credit = sequenceOf(shownCreditNote(draft, vm), CREDIT_NOTE_PREFIX);
  if (credit === undefined)
    errors.nextCreditNote = t("settingsBiz.errors.creditNoteShape");
  else if (credit <= vm.highestCreditNoteIssued)
    errors.nextCreditNote = t("settingsBiz.errors.numberUsed", {
      lowest: sequenceText(CREDIT_NOTE_PREFIX, vm.highestCreditNoteIssued + 1),
    });
  return errors;
}

/** What differs between two drafts, by setting key, with parsed values. A field that fails its check is left out. */
function patchOf(from: Draft, to: Draft, vm: SettingsBizVm): SettingsBizPatch {
  const patch: SettingsBizPatch = {};
  const errors = errorsOf(to, vm);
  const text = (
    field:
      | "tradingName"
      | "company"
      | "registrationNumber"
      | "address"
      | "email",
  ) => {
    if (to[field] !== from[field] && !errors[field])
      patch[KEYS[field]] = to[field].trim();
  };
  text("tradingName");
  text("company");
  text("registrationNumber");
  text("address");
  text("email");
  if (to.vat !== from.vat) patch[KEYS.vat] = to.vat;
  const invoice = sequenceOf(to.nextInvoice ?? "", INVOICE_PREFIX);
  if (
    to.nextInvoice !== from.nextInvoice &&
    invoice &&
    invoice !== vm.nextInvoiceNumber &&
    !errors.nextInvoice
  )
    patch[KEYS.nextInvoice] = invoice;
  const credit = sequenceOf(to.nextCreditNote ?? "", CREDIT_NOTE_PREFIX);
  if (
    to.nextCreditNote !== from.nextCreditNote &&
    credit &&
    credit !== vm.nextCreditNoteNumber &&
    !errors.nextCreditNote
  )
    patch[KEYS.nextCreditNote] = credit;
  return patch;
}

const FIELDS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-14)",
};
const FIELD: CSSProperties = { flex: "1 1 240px", minWidth: 0 };

/** Settings, Business details. */
export function SettingsBizScreen({
  vm,
  onSave,
  onUndo,
}: SettingsBizScreenProps) {
  const ids = useId();
  const draftState = useSettingsDraft(vm, toDraft, comparableOf(vm));
  const { draft, base, failure, edit: change } = draftState;
  const errors = errorsOf(draft, vm);
  const server = failure?.fields ?? {};
  const shownKeys = new Set<string>(Object.values(KEYS));
  const blocked = Object.keys(errors).length > 0;

  const text = (
    field:
      | "tradingName"
      | "company"
      | "registrationNumber"
      | "address"
      | "email",
    label: string,
    placeholder?: string,
  ) => (
    <div style={FIELD}>
      <TextField
        label={label}
        placeholder={placeholder}
        value={draft[field]}
        error={errors[field] ?? server[KEYS[field]]}
        onChange={(value) =>
          change((d) => ({ ...d, [field]: value }), [KEYS[field]])
        }
      />
    </div>
  );

  return (
    <SettingsLayout
      active="biz"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("settingsBiz.title")}
      after={
        <SettingsSaveArea
          visible={draftState.visible}
          forbidden={draftState.forbidden}
          forbiddenText={t("settingsBiz.forbidden")}
          saveBlocked={blocked}
          saving={draftState.saving}
          failed={draftState.unplaced(shownKeys)}
          onUndo={() => {
            draftState.undo();
            onUndo?.();
          }}
          onSave={() =>
            void draftState.saveChanges(patchOf(base, draft, vm), onSave)
          }
        />
      }
    >
      <Card title={t("settingsBiz.invoice.title")}>
        <div style={FIELDS}>
          {text("tradingName", t("settingsBiz.invoice.tradingName"))}
          {text(
            "company",
            t("settingsBiz.invoice.company"),
            t("settingsBiz.placeholders.company"),
          )}
          {text(
            "registrationNumber",
            t("settingsBiz.invoice.registrationNumber"),
            t("settingsBiz.placeholders.registrationNumber"),
          )}
          {text(
            "address",
            t("settingsBiz.invoice.address"),
            t("settingsBiz.placeholders.address"),
          )}
          {text(
            "email",
            t("settingsBiz.invoice.email"),
            t("settingsBiz.placeholders.email"),
          )}
        </div>
      </Card>
      <Card title={t("settingsBiz.vat.title")}>
        <div>
          <SettingRow
            labelId={`${ids}-vat`}
            label={t("settingsBiz.vat.label")}
            note={t(
              draft.vat ? "settingsBiz.vat.noteOn" : "settingsBiz.vat.noteOff",
            )}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-vat`}
              checked={draft.vat}
              onChange={(vat) => change((d) => ({ ...d, vat }), [KEYS.vat])}
            />
          </SettingRow>
        </div>
      </Card>
      <Card title={t("settingsBiz.numbers.title")}>
        <div>
          <SettingRow label={t("settingsBiz.numbers.invoice")}>
            <WithUnit>
              <NumberField
                width={120}
                inputMode="text"
                ariaLabel={t("settingsBiz.numbers.invoiceLabel")}
                value={shownInvoice(draft, vm)}
                error={errors.nextInvoice ?? server[KEYS.nextInvoice]}
                onChange={(nextInvoice) =>
                  change((d) => ({ ...d, nextInvoice }), [KEYS.nextInvoice])
                }
              />
            </WithUnit>
          </SettingRow>
          <SettingRow label={t("settingsBiz.numbers.creditNote")}>
            <WithUnit>
              <NumberField
                width={120}
                inputMode="text"
                ariaLabel={t("settingsBiz.numbers.creditNoteLabel")}
                value={shownCreditNote(draft, vm)}
                error={errors.nextCreditNote ?? server[KEYS.nextCreditNote]}
                onChange={(nextCreditNote) =>
                  change(
                    (d) => ({ ...d, nextCreditNote }),
                    [KEYS.nextCreditNote],
                  )
                }
              />
            </WithUnit>
          </SettingRow>
        </div>
      </Card>
    </SettingsLayout>
  );
}
