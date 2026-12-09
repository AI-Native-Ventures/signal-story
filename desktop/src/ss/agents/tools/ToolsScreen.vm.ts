import type { AgentName } from "@signal-story/ui";

/** What one agent may do with one tool: use it, use it only after asking, or not at all. */
export type ToolAccess = "yes" | "asks" | "no";

export type ToolRow = {
  /** "Search Google Maps". */
  label: string;
  /** One cell per agent, in the order of `ToolsVm.agents`. */
  cells: ToolAccess[];
};

export type ToolsVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  /** The columns, in board order. */
  agents: AgentName[];
  rows: ToolRow[];
};
