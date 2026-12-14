import { Panel } from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";
import { BODY, BODY_BOLD, BODY_SEMI, MUTED } from "./phoneText.ts";

export type PanelFact = {
  /** Stable key for the row. */
  id: string;
  /** The muted words at the left. */
  label: string;
  /** The value at the right: semibold, or bold when `strong`. */
  value: ReactNode;
  strong?: boolean;
};

const LIST: CSSProperties = {
  margin: 0,
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
const ROW: CSSProperties = {
  ...BODY,
  display: "flex",
  justifyContent: "space-between",
  gap: 12,
};
const VALUE: CSSProperties = { ...BODY_SEMI, margin: 0, textAlign: "right" };
const VALUE_STRONG: CSSProperties = {
  ...BODY_BOLD,
  margin: 0,
  textAlign: "right",
};

/** The grey phone panel of label and value rows (my plan, the add confirm, the payment to fix): a description list. */
export function FactPanel({ rows }: { rows: readonly PanelFact[] }) {
  return (
    <Panel surface="phone">
      <dl style={LIST}>
        {rows.map((row) => (
          <div key={row.id} style={ROW}>
            <dt style={MUTED}>{row.label}</dt>
            <dd style={row.strong ? VALUE_STRONG : VALUE}>{row.value}</dd>
          </div>
        ))}
      </dl>
    </Panel>
  );
}
