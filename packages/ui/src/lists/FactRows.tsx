import type { ReactNode } from "react";
import { HairlineRow } from "./HairlineRow.tsx";

export type Fact = {
  /** Stable key for the row. */
  id: string;
  /** The muted word at the left (the term). */
  label: string;
  /** The bold value at the right (its description). */
  value: ReactNode;
};

export type FactRowsProps = {
  rows: readonly Fact[];
};

/**
 * Label and value rows inside a card (Took, 2 minutes), a hairline under each but the last. A description list, so a
 * screen reader pairs every label with its value.
 */
export function FactRows({ rows }: FactRowsProps) {
  return (
    <dl className="ss-fact-rows">
      {rows.map((row, index) => (
        <HairlineRow
          key={row.id}
          surface="admin"
          ruled={index < rows.length - 1}
        >
          <dt className="ss-fact-rows__label">{row.label}</dt>
          <dd className="ss-fact-rows__value">{row.value}</dd>
        </HairlineRow>
      ))}
    </dl>
  );
}
