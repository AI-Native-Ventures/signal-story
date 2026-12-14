import { t } from "@signal-story/i18n";
import { Button, CheckBadge, IconTile, PhoneShell } from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { ClientViewVm, StepCredit } from "./ClientView.vm.ts";
import {
  TEAM_PATHS,
  TeamTabBar,
  TeamTopBar,
  type TeamNavigate,
} from "./TeamFrame.tsx";
import { DetailPanel, SectionLabel, TitleBlock } from "./TeamParts.tsx";
import { formatDay, formatMonth } from "./formatDay.ts";
import { formatRand } from "./formatRand.ts";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };

const EARN_CARD: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-16)",
  borderRadius: "var(--ss-radius-16)",
  background: "var(--ss-color-success-tint)",
};
const EARN_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-meta-size)",
  fontWeight: "var(--ss-type-phone-name-weight)",
  color: "var(--ss-color-success)",
};
const EARN_AMOUNT: CSSProperties = {
  fontSize: "var(--ss-type-h1-phone-size)",
  lineHeight: "var(--ss-type-h1-phone-line-height)",
  fontWeight: "var(--ss-type-h1-phone-weight)",
};
const EARN_PERCENT: CSSProperties = {
  fontSize: "var(--ss-type-phone-strong-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
  color: "var(--ss-color-success)",
};

const STEP_ROW: CSSProperties = {
  display: "flex",
  alignItems: "flex-start",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-12) 0",
  borderBottom: "var(--ss-border-hairline)",
};
const STEP_TEXT: CSSProperties = { ...COLUMN, flex: 1 };
const STEP_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-option-title-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
const STEP_CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const FOOTER: CSSProperties = {
  padding: "0 var(--ss-space-20) var(--ss-space-8)",
};

/** The evidence line under a step: who has it and, when it is hers, the day of her call or message. */
export function creditText(credit: StepCredit): string {
  if (credit === null) return t("entrepreneur.client-view.credit.none");
  if (credit.kind === "signal_story")
    return t("entrepreneur.client-view.credit.signalStory");
  return t(`entrepreneur.client-view.credit.${credit.kind}`, {
    day: formatDay(credit.on),
  });
}

export type ClientViewScreenProps = {
  vm: ClientViewVm;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/ClientView: a client she earns from, what she earns on it and which steps are hers. */
export function ClientViewScreen({ vm, onNavigate }: ClientViewScreenProps) {
  const queryPath = `${TEAM_PATHS.clients}/${vm.id}/query`;
  const go = (path: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(path, event);
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.clients}
          onNavigate={onNavigate}
        />
      }
      footer={
        <div style={FOOTER}>
          <Button
            size="phone-text"
            variant="ghost"
            href={queryPath}
            onClick={go(queryPath)}
          >
            {t("entrepreneur.client-view.query")}
          </Button>
        </div>
      }
      tabBar={<TeamTabBar active="clients" onNavigate={onNavigate} />}
    >
      <TitleBlock
        title={vm.name}
        lede={t("entrepreneur.client-view.lede", {
          trade: vm.trade,
          area: vm.area,
          month: formatMonth(vm.clientSince),
        })}
      />
      <div style={EARN_CARD}>
        <span style={COLUMN}>
          <span style={EARN_LABEL}>{t("entrepreneur.client-view.earn")}</span>
          <span style={EARN_AMOUNT}>
            {t("entrepreneur.client-view.perMonth", {
              amount: formatRand(vm.earn.cents),
            })}
          </span>
        </span>
        <span style={EARN_PERCENT}>
          {t("entrepreneur.client-view.percent", { percent: vm.earn.percent })}
        </span>
      </div>
      <div style={{ ...COLUMN, gap: "var(--ss-space-2)" }}>
        <SectionLabel>{t("entrepreneur.client-view.stepsLabel")}</SectionLabel>
        <ul style={{ ...COLUMN, margin: 0, padding: 0, listStyle: "none" }}>
          {vm.steps.map((row) => (
            <li key={row.step} style={STEP_ROW}>
              {row.credit !== null && row.credit.kind !== "signal_story" ? (
                <CheckBadge size={28} />
              ) : (
                <IconTile size={28} tone="accent-tint" icon="alert-triangle" />
              )}
              <span style={STEP_TEXT}>
                <span style={STEP_TITLE}>
                  {t(`entrepreneur.client-view.step.${row.step}`)}
                </span>
                <span style={STEP_CAPTION}>{creditText(row.credit)}</span>
              </span>
            </li>
          ))}
        </ul>
      </div>
      <DetailPanel
        rows={[
          {
            id: "pays",
            label: t("entrepreneur.client-view.pays"),
            value: t("entrepreneur.client-view.perMonth", {
              amount: formatRand(vm.paysCents),
            }),
          },
          ...(vm.lastPayment === null
            ? []
            : [
                {
                  id: "last",
                  label: t("entrepreneur.client-view.lastPayment"),
                  value: t("entrepreneur.client-view.lastPaymentValue", {
                    day: formatDay(vm.lastPayment.on),
                  }),
                },
              ]),
          {
            id: "lookedAfter",
            label: t("entrepreneur.client-view.lookedAfter"),
            value:
              vm.lookedAfterBy === null
                ? t("entrepreneur.client-view.signalStory")
                : vm.lookedAfterBy.name,
          },
        ]}
      />
    </PhoneShell>
  );
}
