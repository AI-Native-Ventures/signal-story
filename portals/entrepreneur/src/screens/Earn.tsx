import { t } from "@signal-story/i18n";
import {
  Avatar,
  Brand,
  Button,
  EmptyState,
  IconTile,
  Panel,
  PhoneShell,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { EarnCaption, EarnVm } from "./Earn.vm.ts";
import { formatDayShort, formatMonth } from "./formatDay.ts";
import { formatRand } from "./formatRand.ts";
import {
  TEAM_PATHS,
  TeamTabBar,
  TeamTopBar,
  type TeamNavigate,
} from "./TeamFrame.tsx";
import { SectionLabel } from "./TeamParts.tsx";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
const HERO_TOP: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
};
const EYEBROW: CSSProperties = {
  fontSize: "var(--ss-type-eyebrow-size)",
  fontWeight: "var(--ss-type-eyebrow-weight)",
  // The board tracks this word at twice the eyebrow-card tracking.
  letterSpacing:
    "calc(var(--ss-type-eyebrow-card-tracking) + var(--ss-type-eyebrow-card-tracking))",
  color: "var(--ss-color-faint)",
};
const EARNED_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
  color: "var(--ss-color-faint)",
};
const EARNED_AMOUNT: CSSProperties = {
  // The board draws this figure 2 under the display size and 4 under its line height, tracking as display.
  fontSize: "calc(var(--ss-type-display-size) - var(--ss-space-2))",
  lineHeight: "calc(var(--ss-type-display-line-height) - var(--ss-space-4))",
  fontWeight: "var(--ss-type-display-weight)",
  letterSpacing: "var(--ss-type-display-tracking)",
  whiteSpace: "nowrap",
};
const CARD_FOOT: CSSProperties = {
  display: "flex",
  alignItems: "flex-end",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
};
const CARD_FOOT_COL: CSSProperties = {
  display: "flex",
  flexDirection: "column",
};
const CARD_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-mock-time-size)",
  fontWeight: "var(--ss-type-eyebrow-weight)",
  letterSpacing:
    "calc(var(--ss-type-eyebrow-card-tracking) + var(--ss-type-eyebrow-card-tracking))",
  color: "var(--ss-color-faint)",
};
const CARD_NAME: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
  letterSpacing: "var(--ss-type-eyebrow-card-tracking)",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
};
const CARD_DATE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
  whiteSpace: "nowrap",
};
const TILE_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
  color: "var(--ss-color-muted)",
};
const TILE_VALUE: CSSProperties = {
  fontSize: "var(--ss-type-title-md-size)",
  lineHeight: "var(--ss-type-title-md-line-height)",
  fontWeight: "var(--ss-type-title-md-weight)",
};
const TILES: CSSProperties = { display: "flex", gap: "var(--ss-space-10)" };
const FLEX_ONE: CSSProperties = { flex: 1, minWidth: 0 };
const ACTIONS: CSSProperties = { display: "flex" };
const ACTION: CSSProperties = {
  ...COLUMN,
  flex: 1,
  alignItems: "center",
  gap: "var(--ss-space-6)",
  color: "var(--ss-color-ink)",
  textDecoration: "none",
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const MONTH_BLOCK: CSSProperties = { ...COLUMN, gap: "var(--ss-space-2)" };
const ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-12) 0",
};
const ROW_TEXT: CSSProperties = { ...COLUMN, flex: 1, minWidth: 0 };
const ROW_NAME: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-option-title-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const ROW_CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-lh-size)",
  lineHeight: "var(--ss-type-admin-caption-lh-line-height)",
  color: "var(--ss-color-muted)",
};
const ROW_AMOUNT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
  color: "var(--ss-color-success)",
};

/** "31 DEC": the pay day with its short month, in capitals as the card draws it. */
export function payDateText(isoDate: string): string {
  return formatDayShort(isoDate).toUpperCase();
}

/** The grey line under a this-month row's name, from the server's caption kind. */
export function earnCaptionText(caption: EarnCaption): string {
  if (caption.kind === "lookingAfter")
    return t("entrepreneur.earn.caption.lookingAfter");
  if (caption.kind === "eachPercent")
    return t("entrepreneur.earn.caption.eachPercent", {
      percent: caption.percent,
    });
  return t("entrepreneur.earn.caption.percentOf", {
    percent: caption.percent,
    amount: formatRand(caption.cents),
  });
}

export type EarnScreenProps = {
  vm: EarnVm;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Earn and entrepreneur/EarnEmpty: what she earned this month, in commission and support pay. */
export function EarnScreen({ vm, onNavigate }: EarnScreenProps) {
  const go = (path: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(path, event);
  const empty = vm.rows.length === 0;
  const actions = [
    {
      path: TEAM_PATHS.clients,
      icon: "users" as const,
      label: t("entrepreneur.earn.byClient"),
    },
    {
      path: TEAM_PATHS.statements,
      icon: "file-text" as const,
      label: t("entrepreneur.earn.statements"),
    },
    {
      path: TEAM_PATHS.bank,
      icon: "bank" as const,
      label: t("entrepreneur.earn.myBank"),
    },
    {
      path: TEAM_PATHS.link,
      icon: "link" as const,
      label: t("entrepreneur.earn.earnMore"),
    },
  ];
  return (
    <PhoneShell
      topBar={<TeamTopBar frame={vm.frame} onNavigate={onNavigate} />}
      tabBar={<TeamTabBar active="earnings" onNavigate={onNavigate} />}
    >
      <Panel surface="phone" tone="hero">
        <div style={HERO_TOP}>
          <Brand />
          <span style={EYEBROW}>{t("entrepreneur.earn.eyebrow")}</span>
        </div>
        <div style={{ ...COLUMN, gap: "var(--ss-space-2)" }}>
          <span style={EARNED_LABEL}>
            {t("entrepreneur.earn.earnedIn", { month: formatMonth(vm.month) })}
          </span>
          <span style={EARNED_AMOUNT}>{formatRand(vm.totalCents)}</span>
        </div>
        <div style={CARD_FOOT}>
          <span style={{ ...CARD_FOOT_COL, ...FLEX_ONE }}>
            <span style={CARD_LABEL}>{t("entrepreneur.earn.nameLabel")}</span>
            <span style={CARD_NAME}>{vm.nameOnCard}</span>
          </span>
          <span style={{ ...CARD_FOOT_COL, alignItems: "flex-end" }}>
            <span style={CARD_LABEL}>
              {t("entrepreneur.earn.paysOutLabel")}
            </span>
            <span style={CARD_DATE}>{payDateText(vm.payDate)}</span>
          </span>
        </div>
      </Panel>
      <div style={TILES}>
        <div style={FLEX_ONE}>
          <Panel surface="phone" gap={2}>
            <span style={TILE_LABEL}>{t("entrepreneur.earn.commission")}</span>
            <span style={TILE_VALUE}>{formatRand(vm.commissionCents)}</span>
          </Panel>
        </div>
        <div style={FLEX_ONE}>
          <Panel surface="phone" gap={2}>
            <span style={TILE_LABEL}>{t("entrepreneur.earn.supportPay")}</span>
            <span style={TILE_VALUE}>{formatRand(vm.supportCents)}</span>
          </Panel>
        </div>
      </div>
      {empty ? (
        <EmptyState
          icon="card"
          title={t("entrepreneur.earn.empty.title")}
          description={t("entrepreneur.earn.empty.description", {
            percent: vm.stepPercent,
          })}
          action={
            <Button
              size="phone-56"
              variant="primary"
              fullWidth
              href={TEAM_PATHS.calls}
              onClick={go(TEAM_PATHS.calls)}
            >
              {t("entrepreneur.earn.empty.action")}
            </Button>
          }
        />
      ) : (
        <>
          <div style={ACTIONS}>
            {actions.map((a) => (
              <a key={a.path} href={a.path} onClick={go(a.path)} style={ACTION}>
                <IconTile size={48} tone="outline" icon={a.icon} />
                {a.label}
              </a>
            ))}
          </div>
          <div style={MONTH_BLOCK}>
            <SectionLabel>{t("entrepreneur.earn.thisMonth")}</SectionLabel>
            <div style={COLUMN}>
              {vm.rows.map((row, index) => (
                <div
                  key={row.id}
                  style={
                    index < vm.rows.length - 1
                      ? { ...ROW, borderBottom: "var(--ss-border-hairline)" }
                      : { ...ROW, padding: "var(--ss-space-9) 0" }
                  }
                >
                  <Avatar initials={row.initials} size={40} tone={row.tone} />
                  <span style={ROW_TEXT}>
                    <span style={ROW_NAME}>{row.name}</span>
                    <span style={ROW_CAPTION}>
                      {earnCaptionText(row.caption)}
                    </span>
                  </span>
                  <span style={ROW_AMOUNT}>+{formatRand(row.amountCents)}</span>
                </div>
              ))}
            </div>
          </div>
        </>
      )}
    </PhoneShell>
  );
}
