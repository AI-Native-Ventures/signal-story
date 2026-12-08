import { createFileRoute } from "@tanstack/react-router";

import { CompanyMapScreen } from "@/features/cofounder/ui/CompanyMapScreen";
import { useMapShellEnabled } from "@/features/map-shell/useMapShellEnabled";
import { useMediaBreakpoint } from "@/shared/hooks/use-mobile";

export const Route = createFileRoute("/company/map")({
  component: CompanyMapRouteComponent,
  // `hire=1` opens the hire chooser on the map. The map clears it once it has opened.
  validateSearch: (search: Record<string, unknown>): { hire?: "1" } =>
    search.hire === "1" || search.hire === 1 ? { hire: "1" } : {},
});

function CompanyMapRouteComponent() {
  const mapShellEnabled = useMapShellEnabled();
  const isMapCanvasNarrow = useMediaBreakpoint(701);
  return mapShellEnabled && !isMapCanvasNarrow ? null : <CompanyMapScreen />;
}
