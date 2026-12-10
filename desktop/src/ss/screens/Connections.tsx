import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  Card,
  SettingsLayout,
  StatTile,
  StatusBadge,
  Table,
} from "@signal-story/ui";
import type {
  ConnectionGroupId,
  ConnectionRow,
  ConnectionsVm,
} from "./Connections.vm.ts";

// admin/Connections and admin/ConnectionsLater: the 15 outside accounts in six groups, with how each one is doing.
// Library components throughout; the frame is the library's SettingsLayout. Both boards are this screen: the later
// one is the same list with nine accounts not connected (their Open is off).
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type ConnectionsScreenProps = {
  vm: ConnectionsVm;
  /** Called with the account's kind when its Open button is clicked. Never called for an account that is not connected. */
  onOpen?: (kind: string) => void;
  /** Called with the account's kind when "Top up" is clicked (the address registrar, once connected). */
  onTopUp?: (kind: string) => void;
};

/** Rand with a comma between thousands, as the board writes it: R1,240. */
const rand = (amount: number) =>
  `R${Math.floor(amount)
    .toString()
    .replace(/\B(?=(\d{3})+(?!\d))/g, ",")}`;

/** The words the badge shows. "Connected" for a keyed account that works; the board's own words for the three special accounts. */
function StatusCell({ row }: { row: ConnectionRow }) {
  switch (row.status) {
    case "not_connected":
      return <StatusBadge status="not-connected" />;
    case "checking":
      return <StatusBadge status="checking" />;
    case "needs_attention":
      return <StatusBadge status="needs-attention" />;
    case "healthy":
      if (row.balanceRand !== undefined)
        return (
          <Badge tone="success">
            {t("connections.balance", { amount: rand(row.balanceRand) })}
          </Badge>
        );
      if (row.mode === "shared_with_colony")
        return (
          <Badge tone="success">{t("connections.sharedWithColony")}</Badge>
        );
      if (row.mode === "by_browser")
        return <Badge tone="neutral">{t("connections.byBrowser")}</Badge>;
      return <StatusBadge status="connected" />;
  }
}

/** The words for a note a passing check left. Only the notes the relay writes have words; any other is not shown. */
function noteText(note: string | undefined): string | undefined {
  return note === "key_send_only"
    ? t("connDetail.note.key_send_only")
    : undefined;
}

/** The badge, and under it the caveat when the check left one (a sending-only email key). */
function StatusWithNote({ row }: { row: ConnectionRow }) {
  const note = row.status === "healthy" ? noteText(row.note) : undefined;
  if (note === undefined) return <StatusCell row={row} />;
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
      <StatusCell row={row} />
      <Badge tone="neutral">{note}</Badge>
    </div>
  );
}

/** Rows next to each other with the same group make one card, in the order given. */
function groupsOf(rows: readonly ConnectionRow[]) {
  const groups: Array<{ id: ConnectionGroupId; rows: ConnectionRow[] }> = [];
  for (const row of rows) {
    const last = groups[groups.length - 1];
    if (last && last.id === row.group) last.rows.push(row);
    else groups.push({ id: row.group, rows: [row] });
  }
  return groups;
}

/** Settings, Connections. */
export function ConnectionsScreen({
  vm,
  onOpen,
  onTopUp,
}: ConnectionsScreenProps) {
  return (
    <SettingsLayout
      active="connections"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("connections.title")}
    >
      <div
        style={{ display: "flex", flexWrap: "wrap", gap: "var(--ss-space-16)" }}
      >
        <div style={{ flex: "1 1 200px", minWidth: 0, display: "grid" }}>
          <StatTile
            label={t("connections.tiles.connected")}
            value={t("connections.tiles.connectedValue", {
              connected: vm.connected,
              total: vm.total,
            })}
          />
        </div>
        <div style={{ flex: "1 1 200px", minWidth: 0, display: "grid" }}>
          <StatTile label={t("connections.tiles.needYou")} value={vm.needYou} />
        </div>
        <div style={{ flex: "1 1 200px", minWidth: 0, display: "grid" }}>
          <StatTile
            label={t("connections.tiles.keys")}
            value={t("connections.tiles.keysValue")}
            caption={t("connections.tiles.keysNote")}
          />
        </div>
      </div>
      {groupsOf(vm.rows).map((group) => {
        const heading = t(`connections.groups.${group.id}`);
        return (
          <Card key={group.id} title={heading}>
            <Table
              label={t("connections.tableLabel", { group: heading })}
              columns={[
                {
                  key: "account",
                  header: t("connections.columns.account"),
                },
                {
                  key: "usedFor",
                  header: t("connections.columns.usedFor"),
                },
                {
                  key: "usedBy",
                  header: t("connections.columns.usedBy"),
                },
                {
                  key: "status",
                  header: t("connections.columns.status"),
                  hideHeader: true,
                },
                {
                  key: "action",
                  header: t("connections.columns.action"),
                  align: "right",
                  hideHeader: true,
                },
              ]}
              rows={group.rows.map((row) => {
                const connected = row.status !== "not_connected";
                const topUp = connected && row.balanceRand !== undefined;
                return {
                  id: row.kind,
                  cells: {
                    account: <b>{t(`connections.kinds.${row.kind}.name`)}</b>,
                    usedFor: t(`connections.kinds.${row.kind}.usedFor`),
                    usedBy: t(`connections.kinds.${row.kind}.usedBy`),
                    status: <StatusWithNote row={row} />,
                    action: (
                      <Button
                        size="admin-34"
                        variant="secondary"
                        disabled={!connected}
                        onClick={() =>
                          topUp ? onTopUp?.(row.kind) : onOpen?.(row.kind)
                        }
                      >
                        {topUp
                          ? t("connections.actions.topUp")
                          : t("connections.actions.open")}
                      </Button>
                    ),
                  },
                };
              })}
            />
          </Card>
        );
      })}
    </SettingsLayout>
  );
}
