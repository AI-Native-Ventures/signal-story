import { t } from "@signal-story/i18n";
import { Spinner } from "../buttons/Spinner.tsx";
import { Badge, type BadgeTone } from "./Badge.tsx";

/** How a connection to a service (WhatsApp, GitHub, Cloudflare) is doing. */
export type ConnectionStatus = "connected" | "not-connected" | "checking" | "needs-attention";
/** How a computer that runs agents is doing. */
export type ComputerStatus = "online" | "offline" | "standing-by";
export type StatusBadgeStatus = ConnectionStatus | ComputerStatus;

const LOOKS: Record<StatusBadgeStatus, { tone: BadgeTone; key: string }> = {
  connected: { tone: "success", key: "status.connected" },
  "not-connected": { tone: "neutral", key: "status.notConnected" },
  checking: { tone: "info", key: "status.checking" },
  "needs-attention": { tone: "danger", key: "status.needsAttention" },
  online: { tone: "success", key: "status.online" },
  offline: { tone: "danger", key: "status.offline" },
  "standing-by": { tone: "neutral", key: "status.standingBy" },
};

export type StatusBadgeProps = { status: StatusBadgeStatus };

/**
 * The seven connection and computer status looks. The word is always shown, so the meaning never
 * rests on colour alone; "Checking" adds the shared ring before the word.
 */
export function StatusBadge({ status }: StatusBadgeProps) {
  const look = LOOKS[status];
  return (
    <Badge tone={look.tone}>
      {status === "checking" ? <Spinner /> : null}
      {t(look.key)}
    </Badge>
  );
}
