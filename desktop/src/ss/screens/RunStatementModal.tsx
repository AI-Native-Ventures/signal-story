import { t } from "@signal-story/i18n";
import { Button, FactRows, Modal } from "@signal-story/ui";
import { formatRand } from "./entrepreneursMoney.ts";
import type { PayoutLineVm } from "./Payouts.vm.ts";

// "Statement" on a Payouts row: one person's line of the run, read only. No board draws it (canary only), so it is the library
// Modal with the library fact rows. The amounts are the line's own: nothing is added up here.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type RunStatementModalProps = {
  open: boolean;
  onClose: () => void;
  /** "December": the run the statement belongs to. */
  monthLabel: string;
  line: PayoutLineVm;
};

/** One person's statement for a run. */
export function RunStatementModal({
  open,
  onClose,
  monthLabel,
  line,
}: RunStatementModalProps) {
  return (
    <Modal
      open={open}
      onClose={onClose}
      surface="admin"
      eyebrow={line.name}
      title={t("payouts.statement.title", { month: monthLabel })}
      footer={
        <Button size="admin-40" variant="secondary" onClick={onClose}>
          {t("payouts.statement.close")}
        </Button>
      }
    >
      <FactRows
        rows={[
          {
            id: "commission",
            label: t("payouts.columns.commission"),
            value: formatRand(line.commissionCents),
          },
          {
            id: "support",
            label: t("payouts.columns.support"),
            value: formatRand(line.supportCents),
          },
          {
            id: "total",
            label: t("payouts.columns.total"),
            value: formatRand(line.totalCents),
          },
          {
            id: "bank",
            label: t("payouts.columns.bank"),
            value: line.bank
              ? t("payouts.bank", {
                  bank: line.bank.name,
                  last4: line.bank.last4,
                })
              : t("payouts.line.bankNotSet"),
          },
        ]}
      />
    </Modal>
  );
}
