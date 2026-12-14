import { t } from "@signal-story/i18n";
import {
  Button,
  Icon,
  PhoneField,
  PhoneShell,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { useId, useState } from "react";
import { type PayoutSend, type PayoutVm, canSavePayout } from "./Payout.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { DetailPanel, TitleBlock } from "./TeamParts.tsx";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
const LOCK_LINE: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};
const LOCK_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
// The bank dropdown draws the same box as the phone text fields (the board's field), with a chevron at the
// right: the closed trigger matches the board, and the menu of `vm.banks` opens under it when she taps. The
// trigger is a read-only field showing the chosen bank, so no bank outside the dropdown can be typed.
const BANK_LABEL: CSSProperties = {
  marginBottom: "var(--ss-space-6)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
  lineHeight: "var(--ss-type-admin-item-line-height)",
};
const BANK_TRIGGER: CSSProperties = {
  boxSizing: "border-box",
  width: "var(--ss-phone-field-text-width)",
  height: "var(--ss-phone-field-text-height)",
  margin: 0,
  padding: "var(--ss-phone-field-text-padding)",
  border: "var(--ss-phone-field-text-border)",
  borderRadius: "var(--ss-phone-field-text-border-radius)",
  background: "var(--ss-phone-field-text-background)",
  color: "var(--ss-phone-field-text-color)",
  font: "var(--ss-phone-field-text-font)",
  cursor: "pointer",
};
const BANK_CHEVRON: CSSProperties = {
  position: "absolute",
  right: "var(--ss-space-16)",
  top: "50%",
  transform: "translateY(-50%)",
  display: "flex",
  color: "var(--ss-color-muted)",
  pointerEvents: "none",
};
const BANK_MENU: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  border: "var(--ss-phone-field-text-border)",
  borderRadius: "var(--ss-phone-field-text-border-radius)",
  background: "var(--ss-phone-field-text-background)",
  overflow: "hidden",
};
const BANK_OPTION: CSSProperties = {
  padding: "var(--ss-space-12) var(--ss-space-16)",
  textAlign: "left",
  border: 0,
  background: "var(--ss-phone-field-text-background)",
  color: "var(--ss-phone-field-text-color)",
  fontFamily: "var(--ss-font-text)",
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
  cursor: "pointer",
};
const BANK_OPTION_SELECTED: CSSProperties = {
  ...BANK_OPTION,
  fontWeight: "var(--ss-type-phone-strong-weight)",
};

export type PayoutScreenProps = {
  vm: PayoutVm;
  /** Save was tapped with every field filled and a 13 digit ID number. */
  onSave?: (body: PayoutSend) => void;
  /** In the saved view, Change was tapped: the wiring brings the form back. */
  onEdit?: () => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Payout: where we pay you: name as on ID, ID number, bank and account number, before the first payout. */
export function PayoutScreen({
  vm,
  onSave,
  onEdit,
  onNavigate,
}: PayoutScreenProps) {
  // What she has changed; until she changes a field the view model's own value shows. The saved state has no form.
  const [edits, setEdits] = useState<Partial<PayoutSend>>({});
  const form = vm.state === "form" ? vm : null;
  const fields: PayoutSend = {
    nameOnId: edits.nameOnId ?? form?.name ?? "",
    idNumber: edits.idNumber ?? form?.idNumber ?? "",
    bank: edits.bank ?? form?.bank ?? "",
    accountNumber: edits.accountNumber ?? form?.accountNumber ?? "",
  };
  const ready = canSavePayout(fields);
  const saved = vm.state === "saved" ? vm.saved : null;
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.earnings}
          onNavigate={onNavigate}
        />
      }
      footer={
        form === null ? undefined : (
          <StickyFooter>
            <Button
              size="phone-56"
              variant="primary"
              softDisabled={!ready}
              onClick={() => {
                if (ready)
                  onSave?.({
                    nameOnId: fields.nameOnId.trim(),
                    idNumber: fields.idNumber.trim(),
                    bank: fields.bank.trim(),
                    accountNumber: fields.accountNumber.trim(),
                  });
              }}
            >
              {t("entrepreneur.payout.save")}
            </Button>
          </StickyFooter>
        )
      }
    >
      <TitleBlock
        title={t("entrepreneur.payout.title")}
        lede={t("entrepreneur.payout.lede")}
      />
      {form === null ? (
        <div style={{ ...COLUMN, gap: "var(--ss-space-12)" }}>
          <DetailPanel
            rows={[
              {
                id: "bank",
                label: t("entrepreneur.payout.bank"),
                value: saved?.bank,
              },
              {
                id: "account",
                label: t("entrepreneur.payout.savedAccount"),
                value: t("entrepreneur.payout.ending", {
                  last4: saved?.last4 ?? "",
                }),
              },
            ]}
          />
          <Button
            size="phone-44"
            variant="secondary"
            onClick={() => onEdit?.()}
          >
            {t("entrepreneur.payout.change")}
          </Button>
        </div>
      ) : (
        <div style={{ ...COLUMN, gap: "var(--ss-space-16)" }}>
          <PhoneField
            label={t("entrepreneur.payout.name")}
            value={fields.nameOnId}
            onChange={(nameOnId) => setEdits((e) => ({ ...e, nameOnId }))}
          />
          <PhoneField
            label={t("entrepreneur.payout.idNumber")}
            placeholder={t("entrepreneur.payout.idPlaceholder")}
            value={fields.idNumber}
            onChange={(idNumber) => setEdits((e) => ({ ...e, idNumber }))}
          />
          <BankDropdown
            banks={form.banks}
            value={fields.bank}
            onChange={(bank) => setEdits((e) => ({ ...e, bank }))}
          />
          <PhoneField
            label={t("entrepreneur.payout.account")}
            placeholder={t("entrepreneur.payout.accountPlaceholder")}
            value={fields.accountNumber}
            onChange={(accountNumber) =>
              setEdits((e) => ({ ...e, accountNumber }))
            }
          />
          <div style={LOCK_LINE}>
            <Icon name="lock" size={16} />
            <span style={LOCK_TEXT}>{t("entrepreneur.payout.onlyUsed")}</span>
          </div>
        </div>
      )}
    </PhoneShell>
  );
}

/** The bank choice: a dropdown whose options are the view model's banks. The chosen bank shows in the field. */
function BankDropdown({
  banks,
  value,
  onChange,
}: {
  banks: string[];
  value: string;
  onChange: (bank: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const triggerId = useId();
  return (
    <div style={COLUMN}>
      <label style={BANK_LABEL} htmlFor={triggerId}>
        {t("entrepreneur.payout.bank")}
      </label>
      <div style={{ position: "relative" }}>
        <input
          id={triggerId}
          type="text"
          role="combobox"
          readOnly
          value={value}
          style={BANK_TRIGGER}
          aria-haspopup="listbox"
          aria-expanded={open}
          onClick={() => setOpen((o) => !o)}
          onKeyDown={(event) => {
            if (event.key === "Escape") setOpen(false);
            if (event.key === "Enter" || event.key === " ") {
              event.preventDefault();
              setOpen((o) => !o);
            }
          }}
        />
        <span style={BANK_CHEVRON}>
          <Icon name="chevron-down" size={14} />
        </span>
      </div>
      {open ? (
        <div
          role="listbox"
          aria-label={t("entrepreneur.payout.bank")}
          style={BANK_MENU}
        >
          {banks.map((bank) => (
            <button
              key={bank}
              type="button"
              role="option"
              aria-selected={bank === value}
              style={bank === value ? BANK_OPTION_SELECTED : BANK_OPTION}
              onClick={() => {
                onChange(bank);
                setOpen(false);
              }}
            >
              {bank}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
