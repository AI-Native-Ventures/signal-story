import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  Button,
  Card,
  StatTile,
  Table,
  VisuallyHidden,
  navigateClick,
} from "@signal-story/ui";
import type { MouseEvent } from "react";
import { ClientCell } from "./ClientCell.tsx";
import { tCount } from "./countText.ts";
import { RevenueHeader } from "./RevenueHeader.tsx";
import type { RevenueTab } from "./RevenueTabs.tsx";
import { type CreditsVm, creditLeft } from "./RevenueCredits.vm.ts";
import { StatTileRow } from "./StatTileRow.tsx";
import { formatRand } from "./randFormat.ts";

// admin/Credits: Revenue, the Credits and refunds tab. What friends have earned clients, and the refunds made. Refund a
// payment is a button only: the refund itself is made on the payment's own page. Library parts and tokens only
// (scripts/ss-screen-rules.mjs).

export type RevenueCreditsScreenProps = {
  vm: CreditsVm;
  onChoosePeriod?: () => void;
  onExport?: () => Promise<void> | void;
  /** A Revenue tab was chosen (plain left click). */
  onTab?: (tab: RevenueTab, event: MouseEvent<HTMLElement>) => void;
  /** "Refund a payment": a plain left click (the link goes to the payment pages). */
  onRefundPayment?: (event: MouseEvent<HTMLElement>) => void;
  /** A plain left click on a refund's Open. */
  onOpenRefund?: (id: string, event: MouseEvent<HTMLElement>) => void;
};

export function RevenueCreditsScreen({
  vm,
  onChoosePeriod,
  onExport,
  onTab,
  onRefundPayment,
  onOpenRefund,
}: RevenueCreditsScreenProps) {
  return (
    <AdminShell
      nav={<AdminNav active="revenue" counts={{ needs: vm.needsCount }} />}
    >
      <RevenueHeader
        active="credits"
        period={vm.period}
        onChoosePeriod={onChoosePeriod}
        onExport={onExport}
        onTab={onTab}
      />
      <StatTileRow>
        <StatTile
          label={t("p4.credits.tiles.owed")}
          value={formatRand(vm.owedCents)}
          caption={tCount("p4.credits.tiles.clients", vm.clientsOwed)}
        />
        <StatTile
          label={t("p4.credits.tiles.used")}
          value={formatRand(vm.usedThisCycleCents)}
        />
        <StatTile
          label={t("p4.credits.tiles.refunds")}
          value={formatRand(vm.refundsThisCycle.cents)}
          caption={tCount(
            "p4.credits.tiles.payments",
            vm.refundsThisCycle.payments,
          )}
        />
      </StatTileRow>
      <Card title={t("p4.credits.friendTitle")}>
        <Table
          label={t("p4.credits.friendTitle")}
          columns={[
            { key: "client", header: t("p4.credits.columns.client") },
            { key: "friend", header: t("p4.credits.columns.friend") },
            {
              key: "credit",
              header: t("p4.credits.columns.credit"),
              align: "right",
            },
            {
              key: "used",
              header: t("p4.credits.columns.used"),
              align: "right",
            },
            {
              key: "left",
              header: t("p4.credits.columns.left"),
              align: "right",
            },
          ]}
          rows={vm.credits.map((row) => ({
            id: row.id,
            cells: {
              client: <ClientCell name={row.client} initials={row.initials} />,
              friend: row.friend,
              credit: formatRand(row.creditCents),
              used: formatRand(row.usedCents),
              left: <b>{formatRand(creditLeft(row))}</b>,
            },
          }))}
        />
      </Card>
      <Card
        title={t("p4.credits.refundsTitle")}
        action={
          <Button
            size="admin-34"
            variant="secondary"
            href="#revenue/payments"
            onClick={navigateClick("refund", (_id, event) =>
              onRefundPayment?.(event),
            )}
          >
            {t("p4.credits.refundPayment")}
          </Button>
        }
      >
        <Table
          label={t("p4.credits.refundsTitle")}
          columns={[
            { key: "date", header: t("p4.credits.refundColumns.date") },
            { key: "client", header: t("p4.credits.refundColumns.client") },
            {
              key: "amount",
              header: t("p4.credits.refundColumns.amount"),
              align: "right",
            },
            { key: "why", header: t("p4.credits.refundColumns.why") },
            {
              key: "state",
              header: t("p4.credits.refundColumns.state"),
              hideHeader: true,
            },
            {
              key: "action",
              header: t("p4.credits.refundColumns.action"),
              hideHeader: true,
              align: "right",
            },
          ]}
          rows={vm.refunds.map((row) => ({
            id: row.id,
            cells: {
              date: row.date,
              client: <ClientCell name={row.client} initials={row.initials} />,
              amount: <b>{formatRand(row.cents)}</b>,
              why: row.why,
              state: (
                <Badge tone="success" inline>
                  {t("p4.credits.refunded")}
                </Badge>
              ),
              action: (
                <Button
                  size="admin-34"
                  variant="secondary"
                  href={`#revenue/payments/${row.id}`}
                  onClick={navigateClick(row.id, onOpenRefund)}
                >
                  {t("p4.credits.open")}
                  <VisuallyHidden>{`${row.client}, ${row.date}`}</VisuallyHidden>
                </Button>
              ),
            },
          }))}
        />
      </Card>
    </AdminShell>
  );
}
