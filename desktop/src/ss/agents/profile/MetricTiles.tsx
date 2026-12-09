import { StatTile } from "@signal-story/ui";
import { TileRow } from "../TileRow.tsx";
import type { ProfileVm } from "./ProfileScreen.vm.ts";

// The figures under the header: one tile each, level in a row that wraps.

export function MetricTiles({ metrics }: { metrics: ProfileVm["metrics"] }) {
  return (
    <TileRow>
      {metrics.map((metric) => (
        <StatTile
          key={metric.label}
          label={metric.label}
          value={metric.value}
          caption={metric.hint}
        />
      ))}
    </TileRow>
  );
}
