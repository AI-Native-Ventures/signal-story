import { createFileRoute, useNavigate } from "@tanstack/react-router";

import { FirstRunFlow } from "@/ss/computer/FirstRunFlow";
import { useComputerServices } from "@/ss/computer/ComputerServices";
import { ServicesWaiting } from "@/ss/shell/ServicesWaiting";

export const Route = createFileRoute("/first-run")({
  component: FirstRunRoute,
});

/** "Set up this computer": five steps, then Home. Needs the computer services (set up once the app has signed in). */
function FirstRunRoute() {
  const services = useComputerServices();
  const navigate = useNavigate();
  if (!services) return <ServicesWaiting />;
  return (
    <FirstRunFlow
      api={services.api}
      host={services.host}
      signedInAs={services.signedInAs}
      onDone={() => void navigate({ to: "/" })}
      onSignedOut={() => void navigate({ to: "/" })}
    />
  );
}
