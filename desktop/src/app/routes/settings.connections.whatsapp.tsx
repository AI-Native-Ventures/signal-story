import { createFileRoute, useNavigate } from "@tanstack/react-router";

import { ConnWhatsAppPage } from "@/ss/connections/ConnWhatsAppPages";

export const Route = createFileRoute("/settings/connections/whatsapp")({
  component: SettingsWhatsAppRoute,
});

/** Settings, Connections, WhatsApp Business. "Add a number" opens the add dialog. */
function SettingsWhatsAppRoute() {
  const navigate = useNavigate();
  return (
    <ConnWhatsAppPage
      onAdd={() => void navigate({ to: "/settings/connections/whatsapp/add" })}
    />
  );
}
