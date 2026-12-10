import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  AgentPortrait,
  Card,
  CheckBadge,
  ChoicePill,
  HairlineRow,
  PageTitle,
  StatTile,
  Switch,
  Table,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import { AgentsSubNav } from "../AgentsSubNav.tsx";
import { TileRow } from "../TileRow.tsx";
import {
  MODES,
  type TrustMode,
  type TrustRow,
  type TrustVm,
  WITHDRAW_MODES,
  type WithdrawOn,
  type WithdrawTo,
} from "./TrustScreen.vm.ts";

// admin/Autonomy: how much each agent asks before it acts. Four tiles for the week, one row per thing an agent can do with its
// three modes, the list that always waits for a person, and what happens when trust is taken back. Library parts and tokens.

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const WRAP_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const STACK: CSSProperties = { display: "flex", flexDirection: "column" };
const COLUMN: CSSProperties = {
  ...STACK,
  flex: "1 1 420px",
  minWidth: 0,
  gap: "var(--ss-space-16)",
};
const WHAT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-10)",
};
const WHAT_TEXT: CSSProperties = { display: "block" };
const LABEL: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const SUB: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const PILLS: CSSProperties = { display: "flex", gap: "var(--ss-space-6)" };
const PILLS_WIDE: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const TICK: CSSProperties = {
  flex: "none",
  display: "flex",
  marginTop: "1px",
};
const ITEM: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const ITEM_WRAP: CSSProperties = {
  flex: "1 1 260px",
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};

const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };
const CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-stat-caption-size)",
  fontWeight: "var(--ss-type-stat-caption-weight)",
};

function modeLabel(mode: TrustMode): string {
  return t(`p6.agentsTrust.modes.${mode}`);
}

function Modes<T extends TrustMode>({
  modes,
  value,
  gap,
  label,
  labelledBy,
  onPick,
}: {
  modes: readonly T[];
  value: TrustMode;
  gap: CSSProperties;
  /** The group's name when no text on screen names it. */
  label?: string;
  /** The id of the text on screen that names the group. */
  labelledBy?: string;
  onPick?: (mode: T) => void;
}) {
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw
    <div
      role="group"
      aria-label={label}
      aria-labelledby={labelledBy}
      style={gap}
    >
      {modes.map((mode) => (
        <ChoicePill
          key={mode}
          surface="admin"
          selected={value === mode}
          onChange={() => {
            if (value !== mode) onPick?.(mode);
          }}
        >
          {modeLabel(mode)}
        </ChoicePill>
      ))}
    </div>
  );
}

function WhatCell({ row }: { row: TrustRow }) {
  const sub = row.ready ? t("p6.agentsTrust.ready") : row.sub;
  return (
    <span style={WHAT}>
      <AgentPortrait agent={row.agent} size={32} decorative />
      <span style={WHAT_TEXT}>
        <span style={LABEL}>{row.label}</span>
        {sub === undefined ? null : <span style={SUB}>{sub}</span>}
      </span>
    </span>
  );
}

export type TrustScreenProps = {
  vm: TrustVm;
  /** A mode other than the row's current one was picked. The row changes when the caller changes the view model. */
  onMode?: (key: string, mode: TrustMode) => void;
  /** A different fallback was picked for when trust is taken back. */
  onWithdrawTo?: (mode: WithdrawTo) => void;
  /** One of the two "trust is taken back when" switches was used; `on` is the value it asks for. */
  onWithdrawOn?: (which: WithdrawOn, on: boolean) => void;
};

/** The "How much they ask" page of Agents. */
export function TrustScreen({
  vm,
  onMode,
  onWithdrawTo,
  onWithdrawOn,
}: TrustScreenProps) {
  const ids = [useId(), useId(), useId()];
  const { week } = vm;
  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
      <div style={HEAD}>
        <PageTitle surface="admin">{t("p6.agentsTrust.title")}</PageTitle>
      </div>
      <AgentsSubNav active="autonomy" />
      <TileRow>
        <StatTile
          label={t("p6.agentsTrust.week.approvals")}
          value={week.approvals}
        />

        <StatTile
          label={t("p6.agentsTrust.week.changed")}
          value={week.changedByYou}
          caption={
            <span
              style={{ ...MUTED, ...CAPTION }}
            >{`${week.changedPercent}%`}</span>
          }
        />

        <StatTile
          label={t("p6.agentsTrust.week.ready")}
          value={week.readyToTrust}
          caption={
            <span style={{ ...MUTED, ...CAPTION }}>
              {t("p6.agentsTrust.week.readyHint")}
            </span>
          }
        />

        <StatTile
          label={t("p6.agentsTrust.week.time")}
          value={t("p6.agentsTrust.week.minutes", {
            count: week.minutesPerDay,
          })}
        />
      </TileRow>
      <Card>
        <Table
          label={t("p6.agentsTrust.table.label")}
          columns={[
            {
              key: "what",
              header: t("p6.agentsTrust.table.what"),
              rowHeader: true,
            },
            { key: "record", header: t("p6.agentsTrust.table.record") },
            {
              key: "mode",
              header: t("p6.agentsTrust.table.mode"),
              hideHeader: true,
            },
          ]}
          rows={vm.rows.map((row) => ({
            id: row.key,
            cells: {
              what: <WhatCell row={row} />,
              record: row.record,
              mode: (
                <Modes
                  modes={MODES}
                  value={row.mode}
                  gap={PILLS}
                  label={t("p6.agentsTrust.groupFor", { what: row.label })}
                  onPick={(mode) => onMode?.(row.key, mode)}
                />
              ),
            },
          }))}
        />
      </Card>
      <div style={{ ...WRAP_ROW, alignItems: "flex-start" }}>
        <div style={COLUMN}>
          <Card title={t("p6.agentsTrust.always.title")}>
            <div style={STACK}>
              {vm.alwaysWithAdmin.map((text) => (
                <HairlineRow key={text} surface="admin" align="start" gap={12}>
                  <span style={TICK}>
                    <CheckBadge size={22} />
                  </span>
                  <span style={ITEM}>{text}</span>
                </HairlineRow>
              ))}
            </div>
          </Card>
        </div>
        <div style={COLUMN}>
          <Card title={t("p6.agentsTrust.withdraw.title")}>
            <div style={STACK}>
              <HairlineRow surface="admin" wrap>
                <span id={ids[0]} style={ITEM_WRAP}>
                  {t("p6.agentsTrust.withdraw.changed")}
                </span>
                <Switch
                  surface="admin"
                  checked={vm.withdrawOn.changed}
                  onChange={(on) => onWithdrawOn?.("changed", on)}
                  labelledBy={ids[0]}
                />
              </HairlineRow>
              <HairlineRow surface="admin" wrap>
                <span id={ids[1]} style={ITEM_WRAP}>
                  {t("p6.agentsTrust.withdraw.complaint")}
                </span>
                <Switch
                  surface="admin"
                  checked={vm.withdrawOn.complaint}
                  onChange={(on) => onWithdrawOn?.("complaint", on)}
                  labelledBy={ids[1]}
                />
              </HairlineRow>
              <HairlineRow surface="admin" wrap>
                <span id={ids[2]} style={ITEM_WRAP}>
                  {t("p6.agentsTrust.withdraw.goesBackTo")}
                </span>
                <Modes
                  modes={WITHDRAW_MODES}
                  value={vm.withdrawTo}
                  gap={PILLS_WIDE}
                  labelledBy={ids[2]}
                  onPick={(mode) => onWithdrawTo?.(mode)}
                />
              </HairlineRow>
            </div>
          </Card>
        </div>
      </div>
    </AdminShell>
  );
}
