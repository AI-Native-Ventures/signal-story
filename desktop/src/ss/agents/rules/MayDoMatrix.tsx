import { t } from "@signal-story/i18n";
import { Card, HairlineRow, Segmented } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { LEVELS, type Level, type RulesVm } from "./RulesScreen.vm.ts";

// "What <agent> may do": one row per thing, and one segmented group per row to pick how far the agent may go (alone, ask
// first, never). Exactly one level is picked on each row. The group's name carries the row's words for screen readers.

const LABEL: CSSProperties = {
  flex: "1 1 240px",
  fontSize: "var(--ss-type-admin-body-size)",
  fontWeight: "var(--ss-type-admin-body-weight)",
};
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };

const LEVEL_KEY: Record<Level, string> = {
  alone: "p6.agentRules.levels.alone",
  ask_first: "p6.agentRules.levels.askFirst",
  never: "p6.agentRules.levels.never",
};

export type MayDoMatrixProps = {
  agentName: string;
  rows: RulesVm["mayDo"];
  /** A level other than the row's current one was picked. */
  onLevel: (key: string, level: Level) => void;
};

export function MayDoMatrix({ agentName, rows, onLevel }: MayDoMatrixProps) {
  return (
    <Card title={t("p6.agentRules.mayDo.title", { name: agentName })}>
      <div style={LIST}>
        {rows.map((row) => (
          <HairlineRow key={row.key} surface="admin" wrap>
            <span style={LABEL}>{row.label}</span>
            <Segmented
              surface="admin"
              label={t("p6.agentRules.levels.groupFor", { what: row.label })}
              value={row.level}
              options={LEVELS.map((level) => ({
                value: level,
                label: t(LEVEL_KEY[level]),
              }))}
              onChange={(value) => {
                if (value !== row.level) onLevel(row.key, value as Level);
              }}
            />
          </HairlineRow>
        ))}
      </div>
    </Card>
  );
}
