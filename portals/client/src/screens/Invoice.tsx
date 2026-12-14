import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  Divider,
  Panel,
  PhoneShell,
  PhoneTopBar,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import type { InvoiceVm } from "./Invoice.vm.ts";
import { ClientTabBar, type ClientTabBarProps } from "./Payments.tsx";

// The phone outlined panel is a row; the invoice is one column of facts, so the facts sit in this.
const SHEET: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};
const HEAD: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  alignItems: "flex-start",
};
const HEAD_TEXT: CSSProperties = { display: "flex", flexDirection: "column" };
const TITLE: CSSProperties = {
  fontSize: "var(--ss-type-title-md-size)",
  lineHeight: "var(--ss-type-title-md-line-height)",
  fontWeight: "var(--ss-type-title-md-weight)",
};
const NUMBER: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  fontWeight: "var(--ss-type-phone-caption-weight)",
  color: "var(--ss-color-muted)",
};
const FACT: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};
const LABEL: CSSProperties = { color: "var(--ss-color-muted)" };
const VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-phone-item-title-weight)",
  textAlign: "right",
  color: "var(--ss-color-ink)",
};
const TOTAL: CSSProperties = {
  ...VALUE,
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const ACTIONS: CSSProperties = { display: "flex", gap: "var(--ss-space-10)" };
// The board button is 131 wide inside its border and padding, so "Send to WhatsApp" (138) breaks onto two lines
// there; the library button has less padding and would keep it on one.
const SEND_LABEL: CSSProperties = {
  maxWidth: 131,
  textAlign: "center",
  whiteSpace: "normal",
};
const HALF: CSSProperties = { flex: 1, minWidth: 0 };

function Fact({
  label,
  value,
  strong = false,
}: {
  label: string;
  value: ReactNode;
  strong?: boolean;
}) {
  return (
    <div style={FACT}>
      <span style={LABEL}>{label}</span>
      <span style={strong ? TOTAL : VALUE}>{value}</span>
    </div>
  );
}

export type InvoiceScreenProps = {
  vm: InvoiceVm;
  /** "Send to WhatsApp" was pressed: the owner wants the invoice on their phone. */
  onSendWhatsApp?: () => void;
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  onNavigate?: ClientTabBarProps["onNavigate"];
};

/** client/Invoice (board "One invoice"): a paid invoice and receipt, a PDF to save and a way to send it on WhatsApp. */
export function InvoiceScreen({
  vm,
  onSendWhatsApp,
  onBack,
  onNavigate,
}: InvoiceScreenProps) {
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      tabBar={<ClientTabBar active="plan" onNavigate={onNavigate} />}
    >
      <Panel surface="phone" tone="outlined">
        <div style={SHEET}>
          <div style={HEAD}>
            <div style={HEAD_TEXT}>
              <span style={TITLE}>{t("client.invoice.title")}</span>
              <span style={NUMBER}>{vm.number}</span>
            </div>
            <Badge tone="success">{t("client.invoice.paid")}</Badge>
          </div>
          <Divider />
          <Fact label={t("client.invoice.sender")} value={vm.from} />
          <Fact
            label={t("client.invoice.companyNumber")}
            value={vm.companyNumber}
          />
          <Divider />
          <Fact label={t("client.invoice.recipient")} value={vm.to} />
          <Fact label={t("client.invoice.date")} value={vm.date} />
          <Divider />
          {vm.lines.map((line) => (
            <div key={line.id} style={{ display: "contents" }}>
              <Fact label={line.description} value={line.amount} />
              <Fact
                label={t("client.invoice.period", {
                  from: line.period.from,
                  to: line.period.to,
                })}
                value=""
              />
            </div>
          ))}
          <Divider />
          <Fact label={t("client.invoice.total")} value={vm.total} strong />
          <Fact label={t("client.invoice.paidOn")} value={vm.paidOn} />
          <Fact label={t("client.invoice.paidWith")} value={vm.paidWith} />
        </div>
      </Panel>
      <div style={ACTIONS}>
        <div style={HALF}>
          <Button
            size="phone-44"
            variant="secondary"
            icon="download"
            fullWidth
            href={vm.pdfUrl}
          >
            {t("client.invoice.savePdf")}
          </Button>
        </div>
        <div style={HALF}>
          <Button
            size="phone-44"
            variant="secondary"
            fullWidth
            onClick={() => onSendWhatsApp?.()}
          >
            <span style={SEND_LABEL}>{t("client.invoice.sendWhatsApp")}</span>
          </Button>
        </div>
      </div>
    </PhoneShell>
  );
}
