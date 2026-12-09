import { t } from "@signal-story/i18n";
import {
  AgentPortrait,
  Badge,
  Switch,
  Table,
  isPlainLeftClick,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { rand } from "../../screens/pipelineFormat.ts";
import type { AgentRowVm } from "./OverviewScreen.vm.ts";

// The seven agents, one row each: who, what it is doing, today's figures and the On switch. Library Table, portrait,
// badge and switch; only the name cell (a link with the role under it) is arranged here.

const LINK: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
  color: "inherit",
  textDecoration: "none",
};
const NAMES: CSSProperties = { display: "block" };
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const ROLE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

export type AgentTableProps = {
  agents: readonly AgentRowVm[];
  /** A plain left click on an agent's name. A Cmd or Ctrl click opens the link in a new tab. */
  onOpenAgent?: (slug: string) => void;
  /** The On switch of one agent was used; `on` is the value it asks for. The switch moves only when the row's `on` changes. */
  onToggleAgent?: (slug: string, on: boolean) => void;
};

export function AgentTable({
  agents,
  onOpenAgent,
  onToggleAgent,
}: AgentTableProps) {
  return (
    <Table
      label={t("p6.agentsOverview.table.label")}
      columns={[
        {
          key: "agent",
          header: t("p6.agentsOverview.table.agent"),
          rowHeader: true,
        },
        { key: "doingNow", header: t("p6.agentsOverview.table.doingNow") },
        {
          key: "doneToday",
          header: t("p6.agentsOverview.table.doneToday"),
          align: "right",
        },
        {
          key: "without",
          header: t("p6.agentsOverview.table.without"),
          align: "right",
        },
        {
          key: "handedOver",
          header: t("p6.agentsOverview.table.handedOver"),
          align: "right",
        },
        {
          key: "cost",
          header: t("p6.agentsOverview.table.cost"),
          align: "right",
        },
        { key: "on", header: t("p6.agentsOverview.table.on"), align: "right" },
      ]}
      rows={agents.map((agent) => ({
        id: agent.slug,
        cells: {
          agent: (
            <a
              href={`#agent/${agent.slug}`}
              style={LINK}
              onClick={(event) => {
                if (!onOpenAgent || !isPlainLeftClick(event)) return;
                event.preventDefault();
                onOpenAgent(agent.slug);
              }}
            >
              <AgentPortrait agent={agent.slug} size={40} decorative />
              <span style={NAMES}>
                <span style={NAME}>{agent.name}</span>
                <span style={ROLE}>{agent.role}</span>
              </span>
            </a>
          ),
          doingNow: agent.doingNow,
          doneToday: agent.doneToday,
          without: `${agent.withoutPersonPercent}%`,
          handedOver:
            agent.handedOver > 0 ? (
              <Badge tone="danger" inline>
                {agent.handedOver}
              </Badge>
            ) : (
              agent.handedOver
            ),
          cost: rand(agent.costCents / 100),
          on: (
            <Switch
              surface="admin"
              checked={agent.on}
              onChange={(next) => onToggleAgent?.(agent.slug, next)}
              label={t("p6.agentsOverview.table.switch", { name: agent.name })}
            />
          ),
        },
      }))}
    />
  );
}
