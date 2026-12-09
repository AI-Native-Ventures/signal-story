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
import { VisuallyHidden } from "../VisuallyHidden.tsx";
import type { ToolAccess, ToolsVm } from "./ToolsScreen.vm.ts";

// admin/AgentTools: which agent may use which tool. A read-only grid: a tick where it may, "Asks you" where it may after
// asking, nothing where it may not. The board draws the agent's picture over its name, so the grid carries both: the picture
// names the column for assistive technology and the name under it is for the eye. The tool is the row header.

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
function cell(access: ToolAccess): ReactNode {
  if (access === "yes")
    return <CheckBadge size={22} label={t("p6.agentsTools.yes")} />;
  if (access === "asks") {
    return (
      <Badge tone="attention" inline>
        {t("p6.agentsTools.asks")}
      </Badge>
    );
  }
  // The board leaves the cell empty. The words say so to a screen reader and draw nothing.
  return <VisuallyHidden>{t("p6.agentsTools.no")}</VisuallyHidden>;
}

/** The "Tools" page of Agents. Read only: it draws what is allowed and changes nothing. */
export function ToolsScreen({ vm }: { vm: ToolsVm }) {
  const keys = vm.agents.map((agent) => `agent-${agent}`);
  // The board writes each name again under its picture. The column header already names the agent (the picture is a named
  // image), so this row is for the eye only and is hidden from assistive technology: each name is read once.
  const names: Record<string, ReactNode> = {
    tool: (
      <span aria-hidden="true" style={MUTED_HEADING}>
        {t("p6.agentsTools.tool")}
      </span>
    ),
  };
  vm.agents.forEach((agent, index) => {
    names[keys[index] ?? agent] = (
      <span aria-hidden="true" style={HEADING}>
        {t(`status.agents.${agent}`)}
      </span>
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
            {
              key: "tool",
              header: t("p6.agentsTools.tool"),
              hideHeader: true,
              rowHeader: true,
            },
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
