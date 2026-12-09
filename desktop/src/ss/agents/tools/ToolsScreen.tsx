import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  AgentPortrait,
  Badge,
  Card,
  CheckBadge,
  PageTitle,
  Table,
} from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";
import { AgentsSubNav } from "../AgentsSubNav.tsx";
import type { ToolAccess, ToolsVm } from "./ToolsScreen.vm.ts";

// admin/AgentTools: which agent may use which tool. A read-only grid: a tick where it may, "Asks you" where it may after
// asking, nothing where it may not. The board draws the agent's picture over its name, so the grid carries both.

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const HEADING: CSSProperties = {
  fontSize: "var(--ss-type-admin-th-size)",
  fontWeight: "var(--ss-type-admin-th-weight)",
};
const MUTED_HEADING: CSSProperties = {
  ...HEADING,
  color: "var(--ss-color-muted)",
};
const TOOL: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
// The board draws the badge as plain inline text with a tint, so it adds nothing to the line; the library badge is a box,
// so this lifts its padding off the line and the row keeps the board's height.
const BADGE_LINE: CSSProperties = {
  display: "inline-flex",
  // The badge's own padding is lifted off the line (3 above and below), so only its text sits on the baseline.
  margin: "calc(-1 * var(--ss-space-3)) 0",
};

function cell(access: ToolAccess): ReactNode {
  if (access === "yes")
    return <CheckBadge size={22} label={t("p6.agentsTools.yes")} />;
  if (access === "asks") {
    return (
      <span style={BADGE_LINE}>
        <Badge tone="attention">{t("p6.agentsTools.asks")}</Badge>
      </span>
    );
  }
  return null;
}

/** The "Tools" page of Agents. Read only: it draws what is allowed and changes nothing. */
export function ToolsScreen({ vm }: { vm: ToolsVm }) {
  const keys = vm.agents.map((agent) => `agent-${agent}`);
  const names: Record<string, ReactNode> = {
    tool: <span style={MUTED_HEADING}>{t("p6.agentsTools.tool")}</span>,
  };
  vm.agents.forEach((agent, index) => {
    names[keys[index] ?? agent] = (
      <span style={HEADING}>{t(`status.agents.${agent}`)}</span>
    );
  });
  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
      <div style={HEAD}>
        <PageTitle surface="admin">{t("p6.agentsTools.title")}</PageTitle>
      </div>
      <AgentsSubNav active="tools" />
      <Card>
        <Table
          label={t("p6.agentsTools.label")}
          columns={[
            { key: "tool", header: t("p6.agentsTools.tool"), hideHeader: true },
            ...vm.agents.map((agent, index) => ({
              key: keys[index] ?? agent,
              header: <AgentPortrait agent={agent} size={32} />,
            })),
          ]}
          rows={[
            { id: "names", cells: names },
            ...vm.rows.map((row, rowIndex) => {
              const cells: Record<string, ReactNode> = {
                tool: <span style={TOOL}>{row.label}</span>,
              };
              vm.agents.forEach((agent, index) => {
                cells[keys[index] ?? agent] = cell(row.cells[index] ?? "no");
              });
              return { id: `tool-${rowIndex}`, cells };
            }),
          ]}
        />
      </Card>
    </AdminShell>
  );
}
