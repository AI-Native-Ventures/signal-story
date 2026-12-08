import type { ReactNode } from "react";

/**
 * Marks the one control the agent is about to press: an orange ring, 3px thick, 3px off the control. The ring is
 * drawn outside the control's own box and takes no room. It only shows where the agent is; it does not change what
 * the control does.
 */
export function AgentTarget({ children }: { children: ReactNode }) {
  return <span className="ss-agent-target">{children}</span>;
}
