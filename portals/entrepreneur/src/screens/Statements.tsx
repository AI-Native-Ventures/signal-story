import { t } from "@signal-story/i18n";
import { Badge, IconButton, PhoneShell } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { formatDay, formatMonth } from "./formatDay.ts";
import { formatRand } from "./formatRand.ts";
import type { StatementRowVm, StatementsVm } from "./Statements.vm.ts";
import { TeamTabBar, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { TitleBlock } from "./TeamParts.tsx";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
const ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-12) 0",
};
const ROW_TEXT: CSSProperties = { ...COLUMN, flex: 1, minWidth: 0 };
const ROW_MONTH: CSSProperties = {
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const ROW_CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const ROW_SIDE: CSSProperties = {
  ...COLUMN,
  alignItems: "flex-end",
  gap: "var(--ss-space-2)",
};
const ROW_AMOUNT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};

/** The grey line under a statement month: when it pays out, or where it was paid, from the server's row state. */
export function statementCaption(row: StatementRowVm): string {
  return row.state === "soFar"
    ? t("entrepreneur.statements.paysOut", { day: formatDay(row.payDate) })
    : t("entrepreneur.statements.paidTo", {
        bank: row.bankName,
        account: row.accountLast4,
      });
}

export type StatementsScreenProps = {
  vm: StatementsVm;
  /** The download button for this month was tapped. */
  onDownload?: (monthId: string) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Statements: each month she earned, whether it is paid or still to pay, and its statement to download. */
export function StatementsScreen({
  vm,
  onDownload,
  onNavigate,
}: StatementsScreenProps) {
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref="/earnings"
          onNavigate={onNavigate}
        />
      }
      tabBar={<TeamTabBar active="earnings" onNavigate={onNavigate} />}
    >
      <TitleBlock
        title={t("entrepreneur.statements.title")}
        lede={t("entrepreneur.statements.totalSince", {
          amount: formatRand(vm.totalCents),
          month: formatMonth(vm.sinceMonth),
        })}
      />
      <div style={COLUMN}>
        {vm.rows.map((row, index) => (
          <div
            key={row.id}
            style={
              index < vm.rows.length - 1
                ? { ...ROW, borderBottom: "var(--ss-border-hairline)" }
                : ROW
            }
          >
            <span style={ROW_TEXT}>
              <span style={ROW_MONTH}>{formatMonth(row.month)}</span>
              <span style={ROW_CAPTION}>{statementCaption(row)}</span>
            </span>
            <span style={ROW_SIDE}>
              <span style={ROW_AMOUNT}>{formatRand(row.amountCents)}</span>
              {row.state === "soFar" ? (
                <Badge tone="attention">
                  {t("entrepreneur.statements.soFar")}
                </Badge>
              ) : (
                <Badge tone="success">
                  {t("entrepreneur.statements.paid")}
                </Badge>
              )}
            </span>
            <IconButton
              icon="download"
              size="filled"
              label={t("entrepreneur.statements.download", {
                month: formatMonth(row.month),
              })}
              onClick={() => onDownload?.(row.id)}
            />
          </div>
        ))}
      </div>
    </PhoneShell>
  );
}
