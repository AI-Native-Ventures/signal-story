import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { AppConnectionsServices } from "./AppConnectionsServices.tsx";
import { useConnectionRow } from "./ConnPages.tsx";
import { ConnWhatsAppAddPage, ConnWhatsAppPage } from "./ConnWhatsAppPages.tsx";
import {
  type ConnectionsServices,
  useConnectionsServices,
} from "./ConnectionsServices.tsx";

// Settings, WhatsApp. The Signal Story connection screens (the WhatsApp page and the Add page, as drawn on the boards) are
// what Settings shows here. Colony's own WhatsApp panel is not mounted anywhere in the Signal Story app.

/** What `renderSettingsSection("whatsapp")` returns. */
export function SettingsWhatsAppSection() {
  return (
    <AppConnectionsServices>
      <SettingsWhatsAppPages />
    </AppConnectionsServices>
  );
}

/** The WhatsApp page and its Add page, switched in place (Settings has no sub-routes). */
export function SettingsWhatsAppPages() {
  const services = useConnectionsServices();
  if (!services) return null;
  return <Pages services={services} />;
}

function Pages({ services }: { services: ConnectionsServices }) {
  const queryClient = useQueryClient();
  const { query, row } = useConnectionRow(services, "whatsapp_business");
  const [adding, setAdding] = useState(false);
  // Nothing linked yet: the way in is the Add page (adding a number is what connects the account). It stays open once
  // shown, so the webhook address is still on screen after the number is linked and the row turns connected.
  const unlinked =
    query.data !== undefined && (!row || row.status === "not_connected");
  if (unlinked && !adding) setAdding(true);
  if (adding) {
    return (
      <ConnWhatsAppAddPage
        onBack={() => {
          // Read the row again first: a linked number lands on the page, none returns to Add.
          void queryClient
            .invalidateQueries({ queryKey: ["ss"] })
            .then(() => setAdding(false));
        }}
      />
    );
  }
  return <ConnWhatsAppPage onAdd={() => setAdding(true)} />;
}
