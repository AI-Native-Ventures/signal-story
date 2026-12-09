import { HairlineRow } from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";

// Label and value rows inside a card (Took, 2 minutes), a hairline under each but the last. The label is muted at the left,
// the value bold at the right. Used by the hand-over, history, sites and agent stopped screens.

const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };
const STRONG: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};
const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
};

export type Fact = { id: string; label: string; value: ReactNode };

export function FactRows({ rows }: { rows: readonly Fact[] }) {
  return (
    <ul style={LIST}>
      {rows.map((row, index) => (
        <HairlineRow
          as="li"
          key={row.id}
          surface="admin"
          ruled={index < rows.length - 1}
        >
          <span style={MUTED}>{row.label}</span>
          <span style={STRONG}>{row.value}</span>
        </HairlineRow>
      ))}
    </ul>
  );
}
