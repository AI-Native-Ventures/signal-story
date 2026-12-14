import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Breadcrumb,
  CheckBadge,
  CheckList,
  HairlineRow,
  Notice,
  PageTitle,
  StatTile,
  StatusBadge,
} from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";
import type { ConnDetailStatus, ConnRule, ConnTile } from "./ConnDetail.vm.ts";

// The frame the connection pages share (admin/ConnGitHub, admin/ConnCloudflare, admin/ConnWhatsApp): the trail back to
// Connections, the account's name with how it is doing, its actions, a row of figures, and then the page's own cards.
// Library components throughout; the arrangements below use tokens and literal layout sizes only.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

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
  gap: "var(--ss-space-10)",
};
const TILES: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const TILE: CSSProperties = { flex: "1 1 200px", minWidth: 0, display: "grid" };
const BODY: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const COLUMN: CSSProperties = {
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
// The mark in front of a rule an agent may never break: a "!" in the danger tint, 22 across like the tick.
const NO_MARK: CSSProperties = {
  flex: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  boxSizing: "border-box",
  width: 22,
  height: 22,
  marginTop: 1,
  borderRadius: "var(--ss-radius-round)",
  background: "var(--ss-color-danger-tint)",
  color: "var(--ss-color-danger)",
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
};
const TICK: CSSProperties = { flex: "none", display: "flex", marginTop: 1 };
const RULE_LABEL: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const RULE_DETAIL: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-helper-weight)",
  color: "var(--ss-color-muted)",
};
const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
};

const BADGE = {
  connected: "connected",
  checking: "checking",
  needs_attention: "needs-attention",
  not_connected: "not-connected",
} as const;

/** The failure codes the relay's checks use, in the words an admin reads. Anything else is shown as the generic line. */
export function problemText(code: string | undefined): string {
  const known = [
    "key_rejected",
    "token_rejected",
    "token_inactive",
    "domain_not_verified",
    "send_failed",
    "cannot_create_repos",
    "database_error",
    "org_not_found",
    "zone_not_found",
    "unreachable",
    "timeout",
    "number_not_connected",
    "quality_red",
    "webhook_silent",
    "base_url_invalid",
    "check_failed",
    "check_crashed",
    "no_balance",
    "no_home_computer",
    "account_not_active",
    "sender_missing",
    "secret_unreadable",
    "secrets_key_missing",
    "not_configured",
    "live_merchant_on_canary",
    "signature_rejected",
    "no_home_computer",
    "database_error",
  ];
  return code !== undefined && known.includes(code)
    ? t(`connDetail.problem.${code}`)
    : t("connDetail.problem.other");
}

export type ConnDetailFrameProps = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  title: string;
  status: ConnDetailStatus;
  /** The failure code of the last check, shown only while the account needs a person. */
  errorCode?: string;
  /** Buttons at the right of the title. */
  actions?: ReactNode;
  tiles: readonly ConnTile[];
  children?: ReactNode;
};

/** The trail, the title with its badge, the actions, the figures and the page's cards. */
export function ConnDetailFrame({
  needsCount,
  title,
  status,
  errorCode,
  actions,
  tiles,
  children,
}: ConnDetailFrameProps) {
  return (
    <AdminShell
      nav={
        <AdminNav
          active="settings"
          counts={needsCount ? { needs: needsCount } : undefined}
        />
      }
    >
      <Breadcrumb
        items={[
          { label: t("connDetail.breadcrumb.settings"), href: "#settings" },
          {
            label: t("connDetail.breadcrumb.connections"),
            href: "#settings-connections",
          },
        ]}
      />
      <div style={ROW}>
        <div style={WRAP}>
          <PageTitle surface="admin">{title}</PageTitle>
          <StatusBadge status={BADGE[status]} />
        </div>
        {actions ? <div style={ACTIONS}>{actions}</div> : null}
      </div>
      {status === "needs_attention" ? (
        <Notice surface="admin" tone="attention">
          {problemText(errorCode)}
        </Notice>
      ) : null}
      {tiles.length > 0 ? (
        <div style={TILES}>
          {tiles.map((tile) => (
            <div key={tile.id} style={TILE}>
              <StatTile
                label={tile.label}
                value={tile.value}
                caption={tile.caption}
              />
            </div>
          ))}
        </div>
      ) : null}
      {children}
    </AdminShell>
  );
}

/** The page's two columns. `ratio` is the board's flex pair: the wide column and the narrow one. */
export function ConnColumns({
  left,
  right,
  leftFlex,
  rightFlex,
}: {
  left?: ReactNode;
  right?: ReactNode;
  leftFlex: string;
  rightFlex: string;
}) {
  if (!left && !right) return null;
  return (
    <div style={BODY}>
      {left ? <div style={{ ...COLUMN, flex: leftFlex }}>{left}</div> : null}
      {right ? <div style={{ ...COLUMN, flex: rightFlex }}>{right}</div> : null}
    </div>
  );
}

/**
 * What an agent may and may not do with the account. A rule that is allowed is a tick; one that is never allowed (or asks
 * first) is a "!". Library CheckList draws the ticks; the "!" rows are the same row with the danger mark.
 */
export function RuleList({ rules }: { rules: readonly ConnRule[] }) {
  if (rules.every((rule) => rule.allowed)) {
    return (
      <CheckList
        items={rules.map((rule) => ({
          id: rule.id,
          label: rule.label,
          detail: rule.detail,
        }))}
      />
    );
  }
  return (
    <ul style={LIST}>
      {rules.map((rule) => (
        <HairlineRow
          as="li"
          key={rule.id}
          surface="admin"
          align="start"
          justify="start"
        >
          {rule.allowed ? (
            <span style={TICK}>
              <CheckBadge size={22} />
            </span>
          ) : (
            <span
              role="img"
              aria-label={t("connDetail.noMark")}
              style={NO_MARK}
            >
              {"!"}
            </span>
          )}
          <span style={RULE_LABEL}>
            {rule.label}
            {rule.detail ? (
              <span style={RULE_DETAIL}>{rule.detail}</span>
            ) : null}
          </span>
        </HairlineRow>
      ))}
    </ul>
  );
}
