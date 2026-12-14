import { t } from "@signal-story/i18n";
import {
  Button,
  EmptyState,
  Icon,
  PageTitle,
  PhoneShell,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { ClientTabs, type ClientTab } from "./ClientTabs.tsx";
import type { ClientNote, ClientRowVm, ClientsVm } from "./Clients.vm.ts";
import {
  TEAM_PATHS,
  TeamTabBar,
  TeamTopBar,
  type TeamNavigate,
} from "./TeamFrame.tsx";
import { TeamRow } from "./TeamParts.tsx";
import { formatRand } from "./formatRand.ts";

const FOOTER: CSSProperties = {
  padding: "var(--ss-space-12) var(--ss-space-20)",
};
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const BUTTON_LABEL: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};

const amountStyle = (paused: boolean): CSSProperties => ({
  fontSize: "var(--ss-type-phone-body-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
  color: paused ? "var(--ss-color-muted)" : "var(--ss-color-ink)",
});

/** The grey line under a client's name: which steps are hers and her share, from the server's note kind. */
export function noteText(note: ClientNote): string {
  return t(`entrepreneur.clients.note.${note.kind}`, { percent: note.percent });
}

export type ClientsScreenProps = {
  vm: ClientsVm;
  /** A tab was picked. The wiring navigates to the tab's path. */
  onTab?: (tab: ClientTab) => void;
  /** A link was followed (client page, bring in a business, the tab bar, the top bar). */
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Clients and entrepreneur/ClientsEmpty: the businesses she earns from, this month's amount on each. */
export function ClientsScreen({ vm, onTab, onNavigate }: ClientsScreenProps) {
  const link = (path: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(path, event);
  const empty = vm.rows.length === 0;
  const showTabs = !(empty && vm.counts.lookAfter === 0);
  return (
    <PhoneShell
      topBar={<TeamTopBar frame={vm.frame} onNavigate={onNavigate} />}
      footer={
        empty ? undefined : (
          <div style={FOOTER}>
            {/* The board draws the link icon at 18; the library's phone-44 icon is 20, so the icon sits in the label. */}
            <Button
              size="phone-44"
              variant="secondary"
              fullWidth
              href={TEAM_PATHS.link}
              onClick={link(TEAM_PATHS.link)}
            >
              <span style={BUTTON_LABEL}>
                <Icon name="link" size={18} />
                {t("entrepreneur.clients.bringIn")}
              </span>
            </Button>
          </div>
        )
      }
      tabBar={<TeamTabBar active="clients" onNavigate={onNavigate} />}
    >
      <PageTitle surface="phone">{t("entrepreneur.clients.title")}</PageTitle>
      {showTabs ? (
        <ClientTabs active="earn" counts={vm.counts} onTab={onTab} />
      ) : null}
      {empty ? (
        <EmptyState
          icon="users"
          title={t("entrepreneur.clients.empty.title")}
          description={t("entrepreneur.clients.empty.description")}
          action={
            <Button
              size="phone-56"
              variant="primary"
              href={TEAM_PATHS.calls}
              onClick={link(TEAM_PATHS.calls)}
            >
              {t("entrepreneur.clients.empty.action")}
            </Button>
          }
        />
      ) : (
        <div style={LIST}>
          {vm.rows.map((row, index) => (
            <ClientRow
              key={row.id}
              row={row}
              ruled={index < vm.rows.length - 1}
              onOpen={(path) => link(path)}
            />
          ))}
        </div>
      )}
    </PhoneShell>
  );
}

function ClientRow({
  row,
  ruled,
  onOpen,
}: {
  row: ClientRowVm;
  ruled: boolean;
  onOpen: (path: string) => (event: MouseEvent<HTMLElement>) => void;
}) {
  const paused = row.note.kind === "paused";
  const amount = (
    <span style={amountStyle(paused)}>{formatRand(row.amountCents)}</span>
  );
  if (row.kind === "more") {
    return (
      <TeamRow
        title={t("entrepreneur.clients.more", { count: row.count })}
        caption={noteText(row.note)}
        trailing={amount}
        ruled={ruled}
      />
    );
  }
  const path = `${TEAM_PATHS.clients}/${row.id}`;
  return (
    <TeamRow
      title={row.name}
      caption={noteText(row.note)}
      trailing={amount}
      href={row.canOpen ? path : undefined}
      onClick={row.canOpen ? onOpen(path) : undefined}
      ruled={ruled}
    />
  );
}
