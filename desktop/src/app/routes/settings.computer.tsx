import { createFileRoute, useNavigate } from "@tanstack/react-router";

import { ComputerSettings } from "@/ss/computer/ComputerSettings";
import { useComputerServices } from "@/ss/computer/ComputerServices";

export const Route = createFileRoute("/settings/computer")({
  component: SettingsComputerRoute,
});

/** Settings, This computer. A device that is not a computer yet is sent to the first run. */
function SettingsComputerRoute() {
  const services = useComputerServices();
  const navigate = useNavigate();
  if (!services) return null;
  return (
    <ComputerSettings
      api={services.api}
      updateTo={services.updateTo}
      onUpdate={services.onUpdate}
      onNotSetUp={() => void navigate({ to: "/first-run" })}
    />
  );
}
