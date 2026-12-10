import { t } from "@signal-story/i18n";
import { Card, NumberField, WithUnit } from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { RulesVm } from "./RulesScreen.vm.ts";

// "Limits": a few numbers the agent may not go past, each a small field. A wrong value says so under its field. The fields are
// plain text so "R15" and "5" fit the same box. The rows sit straight in the card, so the card's own gap spaces them.

const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-8) 0",
};
const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-body-size)",
  fontWeight: "var(--ss-type-admin-body-weight)",
};

export type LimitsCardProps = {
  rows: RulesVm["limits"];
  /** The words under a field that has something wrong with it, or none. */
  fieldError: (key: string) => string | undefined;
  /** The text in a field changed. */
  onLimit: (key: string, value: string) => void;
};

export function LimitsCard({ rows, fieldError, onLimit }: LimitsCardProps) {
  return (
    <Card title={t("p6.agentRules.limits.title")}>
      {rows.map((row) => (
        <div key={row.key} style={ROW}>
          {/* The field's own name says it; the words beside it are for the eye, so a screen reader does not stop on them twice. */}
          <span aria-hidden="true" style={LABEL}>
            {row.label}
          </span>
          <WithUnit unit={row.unit}>
            <NumberField
              ariaLabel={row.label}
              value={row.value}
              error={fieldError(row.key)}
              onChange={(value) => onLimit(row.key, value)}
            />
          </WithUnit>
        </div>
      ))}
    </Card>
  );
}
