import { createFileRoute, useNavigate } from "@tanstack/react-router";

import { AppConnectionsServices } from "@/ss/connections/AppConnectionsServices";
import { ConnWhatsAppAddPage } from "@/ss/connections/ConnWhatsAppPages";

export const Route = createFileRoute("/settings/connections/whatsapp/add")({
  component: SettingsWhatsAppAddRoute,
});

/** Add a WhatsApp number. Back returns to the WhatsApp page; an added number stays open to show its webhook address. */
function SettingsWhatsAppAddRoute() {
  const navigate = useNavigate();
  const back = () => void navigate({ to: "/settings/connections/whatsapp" });
  return (
    <AppConnectionsServices>
      <ConnWhatsAppAddPage onBack={back} />
    </AppConnectionsServices>
  );
}
