import { t } from "@signal-story/i18n";
import { Button, PhoneShell } from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { GuideTopicVm } from "./GuideTopic.vm.ts";
import {
  TEAM_PATHS,
  TeamTabBar,
  TeamTopBar,
  type TeamNavigate,
} from "./TeamFrame.tsx";
import { TitleBlock } from "./TeamParts.tsx";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
const STEPS: CSSProperties = {
  ...COLUMN,
  gap: "var(--ss-space-20)",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const STEP: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-14)",
  alignItems: "flex-start",
};
const NUMBER: CSSProperties = {
  flex: "none",
  width: "var(--ss-space-32)",
  height: "var(--ss-space-32)",
  borderRadius: "var(--ss-radius-full)",
  background: "var(--ss-color-ink)",
  color: "var(--ss-color-surface)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const STEP_TEXT: CSSProperties = {
  ...COLUMN,
  flex: 1,
  gap: "var(--ss-space-4)",
};
const STEP_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const STEP_BODY: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};
const CLEAR_BLOCK: CSSProperties = { ...COLUMN, gap: "var(--ss-space-10)" };
const CLEAR_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const CLEAR_ROW: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const HALF: CSSProperties = { flex: 1, minWidth: 0, display: "flex" };

export type GuideTopicScreenProps = {
  vm: GuideTopicVm;
  /** "Yes" was tapped: this topic was clear. */
  onFeedback?: (topicId: string, helpful: boolean) => void;
  /** "No, I need help" was tapped: the wiring opens the HelpSheet and posts helpful: false. */
  onNeedHelp?: (topicId: string) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/GuideTopic: one topic's numbered steps, and whether it was clear. */
export function GuideTopicScreen({
  vm,
  onFeedback,
  onNeedHelp,
  onNavigate,
}: GuideTopicScreenProps) {
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.guide}
          onNavigate={onNavigate}
        />
      }
      tabBar={<TeamTabBar active="guide" onNavigate={onNavigate} />}
    >
      <TitleBlock title={vm.title} />
      <ol style={STEPS}>
        {vm.steps.map((step, index) => (
          <li key={step.title} style={STEP}>
            <span style={NUMBER}>{index + 1}</span>
            <span style={STEP_TEXT}>
              <span style={STEP_TITLE}>{step.title}</span>
              <span style={STEP_BODY}>{step.body}</span>
            </span>
          </li>
        ))}
      </ol>
      <div style={CLEAR_BLOCK}>
        <span style={CLEAR_LABEL}>
          {t("entrepreneur.guide-topic.clearQuestion")}
        </span>
        <div style={CLEAR_ROW}>
          <div style={HALF}>
            <Button
              size="phone-44"
              variant="secondary"
              fullWidth
              onClick={() => onFeedback?.(vm.id, true)}
            >
              {t("entrepreneur.guide-topic.yes")}
            </Button>
          </div>
          <div style={HALF}>
            <Button
              size="phone-44"
              variant="secondary"
              fullWidth
              onClick={() => onNeedHelp?.(vm.id)}
            >
              {t("entrepreneur.guide-topic.needHelp")}
            </Button>
          </div>
        </div>
      </div>
    </PhoneShell>
  );
}
