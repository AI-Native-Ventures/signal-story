import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  type BadgeTone,
  Breadcrumb,
  Button,
  Card,
  FactRows,
  Notice,
  PageTitle,
  SettingRow,
  Switch,
  TextField,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import { formatRand, parseRand } from "../shared/money.ts";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import type {
  PaymentMethod,
  PaymentStatus,
  PaymentVm,
  RefundRequest,
} from "./Payment.vm.ts";

// admin/Payment: Revenue, one payment. What was paid, where it went, its history and the refund form. The Refund button
// sits in the page header (the board draws no button in the form card) and sends the form. Library components throughout.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type PaymentScreenProps = {
  vm: PaymentVm;
  /** Send the invoice again. While the promise is pending the button shows its loading ring. */
  onResend?: () => Promise<void> | void;
  /**
   * Refund. Called once per click that passes the checks, with one `idempotencyKey` for as long as the form is open: a retry
   * after a failure sends the same key, so the server refunds once. A resolved promise ends the form (the next refund gets a
   * new key and a fresh form); a rejection keeps it and shows "Refund failed".
   */
  onRefund?: (request: RefundRequest) => Promise<void> | void;
};

const STATUS_TONE: Record<PaymentStatus, BadgeTone> = {
  paid: "success",
  partRefunded: "attention",
  refunded: "neutral",
};

const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const WRAP: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-start",
  gap: "var(--ss-space-10)",
};
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-start",
  gap: "var(--ss-space-16)",
};
const MAIN_COLUMN: CSSProperties = {
  flex: "2 1 420px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const SIDE_COLUMN: CSSProperties = {
  flex: "1 1 280px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const FIELDS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-14)",
};
const FIELD: CSSProperties = { flex: "1 1 240px", minWidth: 0 };
const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const HISTORY_ROW: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-10) 0",
  borderBottom: "1px solid var(--ss-color-hairline)",
};
// The board's last row is 8 tall at each side and has no rule.
const HISTORY_LAST: CSSProperties = {
  ...HISTORY_ROW,
  padding: "var(--ss-space-8) 0",
  borderBottom: "none",
};
const HISTORY_DATE: CSSProperties = {
  flex: "0 0 64px",
  fontSize: "var(--ss-type-admin-th-size)",
  fontWeight: "var(--ss-type-admin-th-weight)",
  color: "var(--ss-color-muted)",
};
const HISTORY_TEXT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  fontWeight: "var(--ss-type-phone-caption-weight)",
};

const methodText = (method: PaymentMethod) =>
  t(`payment.details.method.${method.kind}`, { last4: method.last4 });

/** One key for one open form. A browser or Electron has `crypto.randomUUID`; so does Node, where the tests run. */
const newKey = () => globalThis.crypto.randomUUID();

/** What the refund form holds. It starts from the model and starts again when the model's balance or payment changes. */
type Form = {
  /** The payment and balance it was started from. */
  from: string;
  amount: string;
  why: string;
  alsoStopPlan: boolean;
  takeBackCommission: boolean;
  /** Sent with every attempt of this form, so a retry cannot refund twice. */
  key: string;
};

const startForm = (vm: PaymentVm): Form => ({
  from: `${vm.paymentId}:${vm.unrefundedCents}`,
  amount: formatRand(vm.unrefundedCents),
  why: "",
  alsoStopPlan: false,
  // Nothing to take back when no commission is shown.
  takeBackCommission: vm.split.commission !== null,
  key: newKey(),
});

/** Revenue, one payment. */
export function PaymentScreen({ vm, onResend, onRefund }: PaymentScreenProps) {
  const ids = useId();
  const [state, setState] = useState(() => startForm(vm));
  // The model moved on (another refund went through, another payment opened): the old form is not this payment's.
  let form = state;
  if (form.from !== `${vm.paymentId}:${vm.unrefundedCents}`) {
    form = startForm(vm);
    setState(form);
  }
  const edit = (change: Partial<Form>) => setState({ ...form, ...change });

  const resend = useGuardedAction(onResend, "Send the invoice again");
  const refund = useGuardedAction(async (request: RefundRequest) => {
    await onRefund?.(request);
    // It went through: this form is done. The next refund is a new form with a new key.
    setState((current) =>
      current.key === request.idempotencyKey
        ? { ...startForm(vm), from: current.from }
        : current,
    );
  }, "Refund");

  const cents = parseRand(form.amount);
  const amountError =
    cents === undefined || cents <= 0
      ? t("payment.refund.errors.shape")
      : cents > vm.unrefundedCents
        ? t("payment.refund.errors.over", {
            max: formatRand(vm.unrefundedCents),
          })
        : undefined;
  const commission = vm.split.commission;

  const send = () => {
    if (cents === undefined || amountError) return;
    refund.run({
      cents,
      why: form.why.trim(),
      alsoStopPlan: form.alsoStopPlan,
      takeBackCommission: commission !== null && form.takeBackCommission,
      idempotencyKey: form.key,
    });
  };

  const facts = [
    {
      id: "for",
      label: t("payment.details.for"),
      value: vm.purpose.text,
    },
    {
      id: "plan",
      label: t("payment.details.plan"),
      value: t("payment.details.planValue", {
        amount: formatRand(vm.purpose.planCents),
      }),
    },
    {
      id: "days",
      label: t("payment.details.days"),
      value: t("payment.details.daysValue", {
        charged: vm.purpose.days.charged,
        of: vm.purpose.days.of,
      }),
    },
    {
      id: "method",
      label: t("payment.details.paidWith"),
      value: methodText(vm.method),
    },
    {
      id: "reference",
      label: t("payment.details.reference"),
      value: vm.payfastReference,
    },
    {
      id: "invoice",
      label: t("payment.details.invoice"),
      value: vm.invoiceNumber,
    },
  ];
  const split = [
    {
      id: "keeps",
      label: t("payment.split.keeps"),
      value: formatRand(vm.split.keepsCents),
    },
    ...(commission
      ? [
          {
            id: "commission",
            label: t("payment.split.commission", {
              name: commission.name,
              percent: commission.percent,
            }),
            value: formatRand(commission.cents),
          },
        ]
      : []),
    { id: "fee", label: t("payment.split.fee"), value: vm.split.feeText },
  ];

  return (
    <AdminShell
      nav={<AdminNav active="revenue" counts={{ needs: vm.needsCount }} />}
    >
      <Breadcrumb
        items={[{ label: t("payment.breadcrumb.revenue"), href: "#revenue" }]}
      />
      <div style={ROW}>
        <div style={WRAP}>
          <PageTitle surface="admin">
            {t("payment.title", {
              amount: formatRand(vm.amountCents),
              business: vm.business,
            })}
          </PageTitle>
          <Badge tone={STATUS_TONE[vm.status]}>
            {t(`payment.status.${vm.status}`)}
          </Badge>
        </div>
        <div style={ACTIONS}>
          <Button
            size="admin-34"
            variant="secondary"
            loading={resend.pending}
            onClick={() => resend.run()}
          >
            {t("payment.resend")}
          </Button>
          <Button
            size="admin-40"
            loading={refund.pending}
            disabled={amountError !== undefined}
            onClick={send}
          >
            {t("payment.refund.button")}
          </Button>
        </div>
      </div>
      {resend.failed ? (
        <Notice surface="admin" tone="danger">
          {t("payment.resendFailed")}
        </Notice>
      ) : null}

      <div style={COLUMNS}>
        <div style={MAIN_COLUMN}>
          <Card title={t("payment.details.title")}>
            <FactRows rows={facts} />
          </Card>
          <Card title={t("payment.refund.title")}>
            <div style={FIELDS}>
              <div style={FIELD}>
                <TextField
                  label={t("payment.refund.amount")}
                  value={form.amount}
                  error={amountError}
                  onChange={(amount) => edit({ amount })}
                />
              </div>
              <div style={FIELD}>
                <TextField
                  label={t("payment.refund.why")}
                  placeholder={t("payment.refund.whyPlaceholder")}
                  value={form.why}
                  onChange={(why) => edit({ why })}
                />
              </div>
            </div>
            <div>
              <SettingRow
                labelId={`${ids}-stop`}
                label={t("payment.refund.alsoStopPlan")}
              >
                <Switch
                  surface="admin"
                  labelledBy={`${ids}-stop`}
                  checked={form.alsoStopPlan}
                  onChange={(alsoStopPlan) => edit({ alsoStopPlan })}
                />
              </SettingRow>
              {commission ? (
                <SettingRow
                  labelId={`${ids}-commission`}
                  label={t("payment.refund.takeBackCommission")}
                >
                  <Switch
                    surface="admin"
                    labelledBy={`${ids}-commission`}
                    checked={form.takeBackCommission}
                    onChange={(takeBackCommission) =>
                      edit({ takeBackCommission })
                    }
                  />
                </SettingRow>
              ) : null}
            </div>
            {refund.failed ? (
              <Notice surface="admin" tone="danger">
                {t("payment.refund.failed")}
              </Notice>
            ) : null}
          </Card>
        </div>
        <div style={SIDE_COLUMN}>
          <Card title={t("payment.split.title")}>
            <FactRows rows={split} />
          </Card>
          <Card title={t("payment.history.title")}>
            <ul style={LIST}>
              {vm.history.map((line, index) => (
                <li
                  key={line.id}
                  style={
                    index === vm.history.length - 1 ? HISTORY_LAST : HISTORY_ROW
                  }
                >
                  <span style={HISTORY_DATE}>{line.dateText}</span>
                  <span style={HISTORY_TEXT}>{line.text}</span>
                </li>
              ))}
            </ul>
          </Card>
        </div>
      </div>
    </AdminShell>
  );
}
