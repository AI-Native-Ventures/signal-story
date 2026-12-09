import { StatTile } from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { ProfileVm } from "./ProfileScreen.vm.ts";

// The figures under the header: one tile each, level in a row that wraps.

const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
// A grid, so the one tile inside is as tall as the row and tiles of one row stay level.
const SLOT: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  flex: "1 1 200px",
  minWidth: 0,
};

export function MetricTiles({ metrics }: { metrics: ProfileVm["metrics"] }) {
  return (
    <div style={ROW}>
      {metrics.map((metric) => (
        <div key={metric.label} style={SLOT}>
          <StatTile
            label={metric.label}
            value={metric.value}
            caption={metric.hint}
          />
        </div>
      ))}
    </div>
  );
}
