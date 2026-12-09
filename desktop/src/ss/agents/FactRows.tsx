import { HairlineRow } from "@signal-story/ui";
import type { CSSProperties } from "react";

// A card's list of facts: the name of each in muted text on the left, its value in bold on the right, a hairline between
// rows (none under the last). A fact with no value shows its name alone (the "It cannot" list). Used by Job and Talk.

const STACK: CSSProperties = { display: "flex", flexDirection: "column" };
const NAME: CSSProperties = { color: "var(--ss-color-muted)" };
const VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};

export type Fact = { label: string; value?: string };

export function FactRows({ rows }: { rows: readonly Fact[] }) {
  return (
    <div style={STACK}>
      {rows.map((row, index) => (
        <HairlineRow
          key={row.label}
          surface="admin"
          ruled={index < rows.length - 1}
        >
          <span style={NAME}>{row.label}</span>
          {row.value === undefined ? null : (
            <span style={VALUE}>{row.value}</span>
          )}
        </HairlineRow>
      ))}
    </div>
  );
}
