import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Button,
  Card,
  CheckBadge,
  FactRows,
  HairlineRow,
  StepMarker,
  Table,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { ConnColumns, ConnDetailFrame } from "./ConnDetail.tsx";
import type { ConnTile } from "./ConnDetail.vm.ts";
import type {
  ConnWhatsAppVm,
  WhatsAppQuality,
  WhatsAppSetupItem,
} from "./ConnWhatsApp.vm.ts";

// admin/ConnWhatsApp: Settings, Connections, WhatsApp Business. How the account is doing, what is set up with Meta, the
// numbers and who may send. Library components throughout; the frame is ConnDetail's.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type ConnWhatsAppScreenProps = {
  vm: ConnWhatsAppVm;
  /** "Send a test message" was pressed. */
  onSendTest?: () => void;
  /** "Add a number" was pressed. */
  onAdd?: () => void;
  /** A row's Open button, with the number's connection id. */
  onOpenNumber?: (id: string) => void;
};

const QUALITY_TONE: Record<WhatsAppQuality, BadgeTone> = {
  high: "success",
  medium: "attention",
  low: "danger",
  unknown: "neutral",
};

const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
};
const TICK: CSSProperties = { flex: "none", display: "flex", marginTop: 1 };
const LABEL: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const DETAIL: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-helper-weight)",
  color: "var(--ss-color-muted)",
};

/** The Setup checklist: a tick for what is done, the library's "!" marker for what still needs doing. */
function SetupList({ items }: { items: readonly WhatsAppSetupItem[] }) {
  return (
    <ul style={LIST}>
      {items.map((item) => (
        <HairlineRow
          as="li"
          key={item.id}
          surface="admin"
          align="start"
          justify="start"
        >
          <span style={TICK}>
            {item.done ? (
              <CheckBadge size={22} />
            ) : (
              <StepMarker state="alert" surface="admin" />
            )}
          </span>
          <span style={LABEL}>
            {item.label}
            {item.detail ? <span style={DETAIL}>{item.detail}</span> : null}
          </span>
        </HairlineRow>
      ))}
    </ul>
  );
}

function tilesOf(vm: ConnWhatsAppVm): ConnTile[] {
  const tiles: ConnTile[] = [
    {
      id: "numbers",
      label: t("connWhatsapp.tiles.numbers"),
      value: String(vm.numbersCount),
    },
    {
      id: "newChats",
      label: t("connWhatsapp.tiles.newChats"),
      value: vm.newChatsPerDay,
      caption: t("connWhatsapp.tiles.newChatsNote"),
    },
    {
      id: "quality",
      label: t("connWhatsapp.tiles.quality"),
      value: t(`connWhatsapp.quality.${vm.quality}`),
    },
  ];
  if (vm.lastMessageIn) {
    tiles.push({
      id: "lastMessage",
      label: t("connWhatsapp.tiles.lastMessage"),
      value: vm.lastMessageIn,
    });
  }
  return tiles;
}

/** Settings, Connections, WhatsApp Business. */
export function ConnWhatsAppScreen({
  vm,
  onSendTest,
  onAdd,
  onOpenNumber,
}: ConnWhatsAppScreenProps) {
  return (
    <ConnDetailFrame
      needsCount={vm.needsCount}
      title={t("connWhatsapp.title")}
      status={vm.status}
      errorCode={vm.errorCode}
      actions={
        <>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onSendTest?.()}
          >
            {t("connWhatsapp.sendTest")}
          </Button>
          <Button size="admin-40" onClick={() => onAdd?.()}>
            {t("connWhatsapp.add")}
          </Button>
        </>
      }
      tiles={tilesOf(vm)}
    >
      <ConnColumns
        leftFlex="1 1 420px"
        rightFlex="1 1 420px"
        left={
          <Card title={t("connWhatsapp.setup.title")}>
            <SetupList items={vm.setup} />
          </Card>
        }
        right={
          <>
            <Card title={t("connWhatsapp.numbers.title")}>
              <Table
                label={t("connWhatsapp.numbers.title")}
                columns={[
                  { key: "name", header: t("connWhatsapp.numbers.number") },
                  { key: "brand", header: t("connWhatsapp.numbers.brand") },
                  { key: "quality", header: t("connWhatsapp.numbers.quality") },
                  {
                    key: "cap",
                    header: t("connWhatsapp.numbers.cap"),
                    align: "right",
                  },
                  {
                    key: "sent",
                    header: t("connWhatsapp.numbers.sentToday"),
                    align: "right",
                  },
                  {
                    key: "open",
                    header: t("connWhatsapp.numbers.open"),
                    align: "right",
                    hideHeader: true,
                  },
                ]}
                rows={vm.numbers.map((row) => ({
                  id: row.id,
                  cells: {
                    name: <b>{row.name}</b>,
                    brand: row.brand,
                    quality: (
                      <Badge tone={QUALITY_TONE[row.quality]}>
                        {t(`connWhatsapp.quality.${row.quality}`)}
                      </Badge>
                    ),
                    cap: String(row.cap),
                    sent: String(row.sentToday),
                    open: (
                      <Button
                        size="admin-34"
                        variant="secondary"
                        onClick={() => onOpenNumber?.(row.id)}
                      >
                        {t("connWhatsapp.numbers.open")}
                      </Button>
                    ),
                  },
                }))}
              />
            </Card>
            <Card title={t("connWhatsapp.who.title")}>
              <FactRows
                rows={vm.whoCanSend.map((row) => ({
                  id: row.id,
                  label: row.label,
                  value: row.value,
                }))}
              />
            </Card>
          </>
        }
      />
    </ConnDetailFrame>
  );
}
