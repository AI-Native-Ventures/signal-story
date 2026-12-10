import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Button,
  Card,
  StatTile,
  Table,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { EntrepreneursFrame } from "./EntrepreneursFrame.tsx";
import { PersonCell } from "./EntrepreneursParts.tsx";
import { formatRand } from "./entrepreneursMoney.ts";
import { StatRow, StatSlot } from "./OutreachParts.tsx";
import type { PayoutLineState, PayoutsVm } from "./Payouts.vm.ts";
import { RunStatementModal } from "./RunStatementModal.tsx";

// admin/Payouts: the month's run (what it is, who is paid what and where, whether it is approved) and the runs before it.
// Library parts and tokens. Every amount is the server's own: the tiles read the run's totals and each row its own total, and
// nothing is added up on screen, so a person without bank details (outside the run's total) never changes a figure.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const LINE_CHIP: Record<PayoutLineState, { tone: BadgeTone; key: string }> = {
  ready: { tone: "success", key: "payouts.line.ready" },
  bank_missing: { tone: "danger", key: "payouts.line.bankMissing" },
  approved: { tone: "success", key: "payouts.line.approved" },
  paid: { tone: "success", key: "payouts.line.paid" },
};

const HINT: CSSProperties = {
  alignSelf: "center",
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};

export type PayoutsScreenProps = {
  vm: PayoutsVm;
  /** "Export" the run. */
  onExport?: () => void;
  /** "Approve the December run". Called once however often it is pressed while it is in flight. */
  onApprove?: (runId: string) => Promise<void> | void;
  /** "Mark as paid" on an approved run. Same rule as `onApprove`. */
  onMarkPaid?: (runId: string) => Promise<void> | void;
  /** "Open" on an earlier run. */
  onOpenRun?: (runId: string) => void;
};

/** The Payouts tab of Entrepreneurs. */
export function PayoutsScreen({
  vm,
  onExport,
  onApprove,
  onMarkPaid,
  onOpenRun,
}: PayoutsScreenProps) {
  const { run } = vm;
  const [statementFor, setStatementFor] = useState<string | null>(null);
  const settle = useGuardedAction(async (kind: "approve" | "paid") => {
    await (kind === "approve" ? onApprove?.(run.id) : onMarkPaid?.(run.id));
  }, "Settle a payout run");
  const statementLine = vm.lines.find((line) => line.id === statementFor);

  const action = (() => {
    if (!vm.can.approve) return null;
    if (run.state === "paid") return null;
    if (run.state === "approved") {
      return (
        <Button
          size="admin-40"
          loading={settle.pending}
          onClick={() => settle.run("paid")}
        >
          {t("payouts.actions.markPaid")}
        </Button>
      );
    }
    return (
      <>
        {run.state === "not_ready" ? (
          <span style={HINT}>
            {t("payouts.actions.opensOn", { date: run.payDate })}
          </span>
        ) : null}
        <Button
          size="admin-40"
          disabled={run.state === "not_ready"}
          loading={settle.pending}
          onClick={() => settle.run("approve")}
        >
          {t("payouts.actions.approve", { month: run.monthLabel })}
        </Button>
      </>
    );
  })();

  return (
    <EntrepreneursFrame
      active="payouts"
      needsCount={vm.needsCount}
      actions={
        <>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onExport?.()}
          >
            {t("payouts.actions.export")}
          </Button>
          {action}
        </>
      }
    >
      <StatRow>
        <StatSlot>
          <StatTile
            label={t("payouts.tiles.run", { month: run.monthLabel })}
            value={formatRand(run.totalCents)}
            caption={t("payouts.tiles.paysOn", { date: run.payDate })}
          />
        </StatSlot>
        <StatSlot>
          <StatTile
            label={t("payouts.tiles.commission")}
            value={formatRand(run.commissionCents)}
          />
        </StatSlot>
        <StatSlot>
          <StatTile
            label={t("payouts.tiles.support")}
            value={formatRand(run.supportCents)}
          />
        </StatSlot>
        <StatSlot>
          <StatTile
            label={t("payouts.tiles.bankMissing")}
            value={run.missingBankCount}
          />
        </StatSlot>
      </StatRow>
      {settle.failed ? <span role="alert">{t("payouts.failed")}</span> : null}
      <Card title={run.payDate}>
        <Table
          label={t("payouts.tableLabel")}
          columns={[
            { key: "person", header: t("payouts.columns.entrepreneur") },
            {
              key: "commission",
              header: t("payouts.columns.commission"),
              align: "right",
            },
            {
              key: "support",
              header: t("payouts.columns.support"),
              align: "right",
            },
            {
              key: "total",
              header: t("payouts.columns.total"),
              align: "right",
            },
            { key: "bank", header: t("payouts.columns.bank") },
            {
              key: "state",
              header: t("payouts.columns.state"),
              hideHeader: true,
            },
            {
              key: "statement",
              header: t("payouts.columns.statement"),
              align: "right",
              hideHeader: true,
            },
          ]}
          rows={vm.lines.map((line) => ({
            id: line.id,
            cells: {
              person: <PersonCell initials={line.initials} name={line.name} />,
              commission: formatRand(line.commissionCents),
              support: formatRand(line.supportCents),
              total: <b>{formatRand(line.totalCents)}</b>,
              bank: line.bank
                ? t("payouts.bank", {
                    bank: line.bank.name,
                    last4: line.bank.last4,
                  })
                : t("payouts.line.bankNotSet"),
              state: (
                <Badge tone={LINE_CHIP[line.state].tone}>
                  {t(LINE_CHIP[line.state].key)}
                </Badge>
              ),
              statement: (
                <Button
                  size="admin-34"
                  variant="secondary"
                  onClick={() => setStatementFor(line.id)}
                >
                  {t("payouts.line.statement")}
                </Button>
              ),
            },
          }))}
        />
      </Card>
      <Card title={t("payouts.earlier.title")}>
        <Table
          label={t("payouts.earlier.tableLabel")}
          columns={[
            { key: "month", header: t("payouts.earlier.columns.month") },
            {
              key: "people",
              header: t("payouts.earlier.columns.people"),
              align: "right",
            },
            {
              key: "total",
              header: t("payouts.earlier.columns.total"),
              align: "right",
            },
            {
              key: "state",
              header: t("payouts.earlier.columns.state"),
              hideHeader: true,
            },
            {
              key: "open",
              header: t("payouts.earlier.columns.open"),
              align: "right",
              hideHeader: true,
            },
          ]}
          rows={vm.earlier.map((earlier) => ({
            id: earlier.id,
            cells: {
              month: earlier.monthLabel,
              people: earlier.people,
              total: <b>{formatRand(earlier.totalCents)}</b>,
              state: (
                <Badge tone="success">
                  {t("payouts.earlier.paid", { date: earlier.paidOn })}
                </Badge>
              ),
              open: (
                <Button
                  size="admin-34"
                  variant="secondary"
                  onClick={() => onOpenRun?.(earlier.id)}
                >
                  {t("payouts.earlier.open")}
                </Button>
              ),
            },
          }))}
        />
      </Card>
      {statementLine !== undefined ? (
        <RunStatementModal
          open
          onClose={() => setStatementFor(null)}
          monthLabel={run.monthLabel}
          line={statementLine}
        />
      ) : null}
    </EntrepreneursFrame>
  );
}
