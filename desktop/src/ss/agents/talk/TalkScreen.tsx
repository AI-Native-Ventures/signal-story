import { AdminNav, AdminShell, Card } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { AgentFrame, type AgentFrameTab } from "../AgentFrame.tsx";
import { CanSeeCard } from "./CanSeeCard.tsx";
import { TalkPanel } from "./TalkPanel.tsx";
import type { TalkVm } from "./TalkScreen.vm.ts";

// admin/AgentChat: talk to one agent. The header and tab strip are AgentFrame; below it the conversation in a card and, beside
// it, what the agent can see and what it cannot do.

const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const MAIN_COLUMN: CSSProperties = { flex: "2 1 480px", minWidth: 0 };
const SIDE_COLUMN: CSSProperties = {
  flex: "1 1 260px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};

export type TalkScreenProps = {
  vm: TalkVm;
  /** Send was pressed, or Enter in the field, with the text. */
  onSend?: (text: string) => Promise<void> | void;
  /** A quick answer was pressed, with its words. */
  onQuickAnswer?: (answer: string) => void;
  /** The On switch was used; `on` is the value it asks for. The switch moves only when `vm.agent.on` changes. */
  onToggleOn?: (on: boolean) => void;
  /** Pause was pressed. */
  onPause?: () => void;
  /** A tab other than Talk was pressed. */
  onTab?: (tab: AgentFrameTab) => void;
};

/** Talk to one agent. */
export function TalkScreen({
  vm,
  onSend,
  onQuickAnswer,
  onToggleOn,
  onPause,
  onTab,
}: TalkScreenProps) {
  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
      <AgentFrame
        agent={vm.agent}
        tab="talk"
        onToggle={onToggleOn}
        onPause={onPause}
        // "Talk to <agent>" and the Talk tab are this page.
        onNavigate={(tab) => {
          if (tab !== "talk") onTab?.(tab);
        }}
      >
        <div style={COLUMNS}>
          <div style={MAIN_COLUMN}>
            <Card>
              <TalkPanel
                vm={vm}
                onSend={onSend}
                onQuickAnswer={onQuickAnswer}
              />
            </Card>
          </div>
          <div style={SIDE_COLUMN}>
            <CanSeeCard canSee={vm.canSee} cannot={vm.cannot} />
          </div>
        </div>
      </AgentFrame>
    </AdminShell>
  );
}
