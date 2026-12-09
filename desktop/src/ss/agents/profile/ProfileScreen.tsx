import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Button,
  isPlainLeftClick,
  Notice,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { AgentFrame, type AgentFrameTab } from "../AgentFrame.tsx";
import { VisuallyHidden } from "../VisuallyHidden.tsx";
import { AboutCard } from "./AboutCard.tsx";
import { DoingNow, PerDay } from "./DoingNow.tsx";
import { LatestWork } from "./LatestWork.tsx";
import { MetricTiles } from "./MetricTiles.tsx";
import type { ProfileVm } from "./ProfileScreen.vm.ts";

// admin/Agent: one agent's Profile tab. The header and tab strip are AgentFrame; below it a banner when something was held
// back, the agent's figures, then two columns: what it is doing, its chart and latest work, and who it is.

const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const MAIN_COLUMN: CSSProperties = {
  flex: "2 1 560px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const SIDE_COLUMN: CSSProperties = {
  flex: "1 1 320px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const BANNER_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  color: "var(--ss-color-danger)",
};

export type ProfileScreenProps = {
  vm: ProfileVm;
  /** The On switch was used; `on` is the value it asks for. The switch moves only when `vm.agent.on` changes. */
  onToggleOn?: (on: boolean) => void;
  /** Open was pressed on the held-back banner or on a row of latest work. */
  onOpenJob?: (jobId: string) => void;
  /** "Talk to <agent>" was pressed. */
  onTalk?: () => void;
  /** Pause was pressed. */
  onPause?: () => void;
  /** A tab other than Profile or Talk was pressed. */
  onTab?: (tab: AgentFrameTab) => void;
  /** See all was pressed on Latest work. */
  onSeeAllWork?: () => void;
};

/** One agent's Profile tab. */
export function ProfileScreen({
  vm,
  onToggleOn,
  onOpenJob,
  onTalk,
  onPause,
  onTab,
  onSeeAllWork,
}: ProfileScreenProps) {
  const navigate = (tab: AgentFrameTab) => {
    if (tab === "talk") onTalk?.();
    else if (tab !== "profile") onTab?.(tab);
  };
  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
      <AgentFrame
        agent={vm.agent}
        tab="profile"
        onToggle={onToggleOn}
        onPause={onPause}
        onNavigate={navigate}
      >
        {vm.heldBack ? (
          <Notice surface="admin" tone="danger" layout="row">
            <span style={BANNER_TEXT}>{vm.heldBack.text}</span>
            <Button
              size="admin-34"
              variant="secondary"
              href={`#job/${vm.heldBack.jobId}`}
              onClick={(event) => {
                if (!vm.heldBack || !onOpenJob || !isPlainLeftClick(event))
                  return;
                event.preventDefault();
                onOpenJob(vm.heldBack.jobId);
              }}
            >
              {t("p6.agentProfile.open")}
              <VisuallyHidden>{` ${vm.heldBack.business}`}</VisuallyHidden>
            </Button>
          </Notice>
        ) : null}
        <MetricTiles metrics={vm.metrics} />
        <div style={COLUMNS}>
          <div style={MAIN_COLUMN}>
            <DoingNow vm={vm} />
            <PerDay vm={vm} />
            <LatestWork
              agent={vm.agent}
              rows={vm.latest}
              onOpenJob={onOpenJob}
              onSeeAll={onSeeAllWork}
            />
          </div>
          <div style={SIDE_COLUMN}>
            <AboutCard about={vm.about} />
          </div>
        </div>
      </AgentFrame>
    </AdminShell>
  );
}
