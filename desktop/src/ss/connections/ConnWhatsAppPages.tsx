import { t } from "@signal-story/i18n";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { ConnectionRowLike } from "../screens/ConnDetail.vm.ts";
import { ConnMessage } from "../screens/ConnMessage.tsx";
import { ConnWhatsAppScreen } from "../screens/ConnWhatsApp.tsx";
import {
  type ConnWhatsAppVm,
  connWhatsAppVmFromRow,
  qualityFromMeta,
} from "../screens/ConnWhatsApp.vm.ts";
import { ConnWhatsAppAddScreen } from "../screens/ConnWhatsAppAdd.tsx";
import type { ConnWhatsAppAddVm } from "../screens/ConnWhatsAppAdd.vm.ts";
import { REFRESH_MS, useConnectionRow } from "./ConnPages.tsx";
import {
  type ConnectionsServices,
  type WhatsAppAdded,
  type WhatsAppOverview,
  useConnectionsServices,
} from "./ConnectionsServices.tsx";

// The WhatsApp Business pages the routes mount. The relay's row (status, why it needs a person) comes from the connections
// list; the numbers, caps and the last message in come from Colony (`whatsappOverview`). Nothing is copied into state: the
// page is rebuilt from the query data on every render.

/** "2 min ago", "3 hours ago". */
export function agoText(minutes: number): string {
  if (minutes < 1) return t("connWhatsapp.ago.justNow");
  if (minutes < 60) return t("connWhatsapp.ago.minutes", { n: minutes });
  if (minutes < 24 * 60) {
    return t("connWhatsapp.ago.hours", { n: Math.floor(minutes / 60) });
  }
  return t("connWhatsapp.ago.days", { n: Math.floor(minutes / (24 * 60)) });
}

/** The page's view model from the relay's row and Colony's overview. */
export function whatsappVm(
  row: ConnectionRowLike,
  overview: WhatsAppOverview | undefined,
): ConnWhatsAppVm {
  const numbers = (overview?.numbers ?? []).map((n, index) => ({
    id: n.id,
    name: t("connWhatsapp.numbers.name", { n: index + 1 }),
    brand: n.verifiedName,
    quality: qualityFromMeta(n.quality),
    cap: n.dailyNewChatCap,
    sentToday: n.sentToday,
  }));
  const setup = [
    {
      id: "numbers",
      label: t("connWhatsapp.setup.items.numbers"),
      detail: t("connWhatsapp.setup.items.numbersDetail", {
        count: numbers.length,
      }),
      done: numbers.length > 0,
    },
    {
      id: "messages",
      label: t("connWhatsapp.setup.items.messages"),
      detail: t("connWhatsapp.setup.items.messagesDetail"),
      done: row.status === "healthy",
    },
  ];
  const whoCanSend = ["offers", "notices", "codes", "freeText"].map((id) => ({
    id,
    label: t(`connWhatsapp.who.${id}`),
    value: t(`connWhatsapp.who.${id}Value`),
  }));
  return connWhatsAppVmFromRow(row, {
    newChatsPerDay: overview?.newChatsPerDay ?? "",
    setup,
    numbers,
    whoCanSend,
    ...(overview?.lastMessageMinutesAgo !== undefined
      ? { lastMessageIn: agoText(overview.lastMessageMinutesAgo) }
      : {}),
  });
}

export type ConnWhatsAppPageProps = {
  /** "Add a number": the route opens the add dialog. */
  onAdd?: () => void;
  /** A row's Open button, with the number's connection id. */
  onOpenNumber?: (id: string) => void;
};

/** Settings, Connections, WhatsApp Business. */
export function ConnWhatsAppPage(props: ConnWhatsAppPageProps) {
  const services = useConnectionsServices();
  if (!services) return null;
  return <ConnWhatsAppLoaded services={services} {...props} />;
}

function ConnWhatsAppLoaded({
  services,
  onAdd,
  onOpenNumber,
}: ConnWhatsAppPageProps & { services: ConnectionsServices }) {
  const { query, row } = useConnectionRow(services, "whatsapp_business");
  const overview = useQuery({
    queryKey: ["ss", "whatsapp-overview"],
    queryFn: async () => (await services.api.whatsappOverview?.()) ?? null,
    refetchInterval: REFRESH_MS,
  });
  if (query.isError && !row) {
    return (
      <ConnMessage
        title={t("connWhatsapp.title")}
        message={t("connDetail.loadFailed")}
      />
    );
  }
  if (!query.data) return null;
  if (!row || row.status === "not_connected") {
    return (
      <ConnMessage
        title={t("connWhatsapp.title")}
        message={t("connDetail.notConnected")}
      />
    );
  }
  const sendTest = services.api.sendWhatsappTest;
  return (
    <ConnWhatsAppScreen
      vm={whatsappVm(row, overview.data ?? undefined)}
      onAdd={onAdd}
      onOpenNumber={onOpenNumber}
      onSendTest={sendTest ? () => void sendTest() : undefined}
    />
  );
}

export type ConnWhatsAppAddPageProps = {
  /** Back: the route returns to the WhatsApp page. */
  onBack?: () => void;
  /** The number was added to Colony and linked here. The page stays open to show the webhook address. */
  onCodeSent?: (added: WhatsAppAdded | undefined) => void;
};

/**
 * The add dialog's page. "Send the code" adds the typed number through Colony's endpoints and links it here; a refusal is
 * shown under the number; when no service is wired it says so instead of doing nothing. Once the number is added the
 * dialog moves to the test step and shows the webhook address to give Meta.
 */
export function ConnWhatsAppAddPage({
  onBack,
  onCodeSent,
}: ConnWhatsAppAddPageProps) {
  const services = useConnectionsServices();
  const [refused, setRefused] = useState<string | undefined>(undefined);
  const [added, setAdded] = useState<WhatsAppAdded | undefined>(undefined);
  if (!services) return null;
  const done = added !== undefined;
  const vm: ConnWhatsAppAddVm = {
    steps: (["facebook", "business", "verify", "test"] as const).map(
      (id, index) => ({
        id,
        label: t(`connWhatsappAdd.step.${id}`),
        state: done
          ? index < 3
            ? "done"
            : "current"
          : index < 2
            ? "done"
            : index === 2
              ? "current"
              : "todo",
      }),
    ),
    number: "",
    name: "",
    method: "sms",
    checks: [
      { id: "notUsed", label: t("connWhatsappAdd.check.notUsed") },
      { id: "canReceive", label: t("connWhatsappAdd.check.canReceive") },
    ],
    ...(refused ? { numberError: refused } : {}),
    ...(added ? { webhookUrl: added.webhookUrl } : {}),
  };
  return (
    <ConnWhatsAppAddScreen
      vm={vm}
      onBack={onBack}
      onSendCode={(draft) => {
        setRefused(undefined);
        const send = services.api.requestWhatsappCode;
        if (!send) {
          // Never a button that does nothing: no service means the number cannot be added from here.
          setRefused(t("connWhatsappAdd.error.noService"));
          return;
        }
        send(draft).then(
          (result) => {
            setAdded(result ?? undefined);
            onCodeSent?.(result ?? undefined);
          },
          (error: unknown) =>
            setRefused(
              error instanceof Error && error.message
                ? error.message
                : t("connWhatsappAdd.numberError"),
            ),
        );
      }}
    />
  );
}
