import { createFileRoute, useNavigate } from "@tanstack/react-router";

import { ConnWhatsAppAddPage } from "@/ss/connections/ConnWhatsAppPages";

export const Route = createFileRoute("/settings/connections/whatsapp/add")({
  component: SettingsWhatsAppAddRoute,
});

/** Add a WhatsApp number. Back, or a sent code, returns to the WhatsApp page. */
function SettingsWhatsAppAddRoute() {
  const navigate = useNavigate();
  const back = () => void navigate({ to: "/settings/connections/whatsapp" });
  return <ConnWhatsAppAddPage onBack={back} onCodeSent={back} />;
}
