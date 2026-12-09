import { t } from "@signal-story/i18n";
import {
  AgentPortrait,
  type AgentName,
  Badge,
  type BadgeTone,
  Breadcrumb,
  Button,
  PageTitle,
  Switch,
  type TabLink,
  UnderlineTabs,
  navigateClick,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
  useId,
} from "react";

// The header and tab strip every one-agent screen shares: the trail (Agents / Designer), the picture, name, status chip and
// role line, the On switch, Pause and "Talk to <agent>", and the five tabs. A screen puts its own blocks inside; they
// follow the tab strip as siblings, so the page's 20 gap runs through them. Library parts only. Everything shown comes
// from props: the switch is the agent's `on` value (never a copy), the open tab is `tab`.

/** What the chip beside the name says. The words are the Agents board's own. */
export type AgentFrameStatus = "running" | "done" | "needs-person";

/** The tabs in board order. */
export type AgentFrameTab = "profile" | "rules" | "work" | "history" | "talk";

export type AgentFrameAgent = {
  id: AgentName;
  /** "Designer". A proper name, so it comes from the data, not the catalogue. */
  name: string;
  /** "Creative Director. Designs each website and first week of posts." */
  role: string;
  status: AgentFrameStatus;
  /** The On switch. */
  on: boolean;
};

const TABS: readonly AgentFrameTab[] = [
  "profile",
  "rules",
  "work",
  "history",
  "talk",
];

const STATUS: Record<AgentFrameStatus, { tone: BadgeTone; key: string }> = {
  "needs-person": { tone: "danger", key: "p6.agentFrame.status.needsPerson" },
  // Running is not drawn as a chip on any board (the Agents board writes it as plain muted text), so it takes the library's
  // neutral grey, the look the boards give a quiet state ("Started"), not an invented colour.
  running: { tone: "neutral", key: "p6.agentFrame.status.running" },
  done: { tone: "success", key: "p6.agentFrame.status.done" },
};

function tabItems(agent: Pick<AgentFrameAgent, "id">): TabLink[] {
  return TABS.map((id) => ({
    id,
    label: t(`p6.agentFrame.tabs.${id}`),
    // In-page placeholder hrefs until the routes are wired.
    href: `#agent/${agent.id}/${id}`,
  }));
}

/** The five tab labels in board order. */
export function agentTabLabels(): string[] {
  return tabItems({ id: "scout" }).map((tab) => tab.label);
}

export type AgentFrameProps = {
  agent: AgentFrameAgent;
  /** The tab on screen. */
  tab: AgentFrameTab;
  /** The page's own blocks, drawn after the tab strip. */
  children?: ReactNode;
  /** The On switch was used; `on` is the value it asks for. The switch moves only when `agent.on` changes. */
  onToggle?: (on: boolean) => void;
  /** Pause was clicked. */
  onPause?: () => void;
  /** A plain left click on a tab, or on "Talk to <agent>" (which reports `talk`). A Cmd or Ctrl click opens a new tab. */
  onNavigate?: (tab: AgentFrameTab, event: MouseEvent<HTMLElement>) => void;
};

const HEADER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const WHO: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-16)",
};
const NAMES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-4)",
};
const NAME_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-10)",
};
// The board's role line is 16. The admin ladder has 15 and 14 but no 16 (tokens.css), so this is the one 1rem body token.
const ROLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  color: "var(--ss-color-muted)",
};
const CONTROLS: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const ON: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};

/** The agent header, the Agents trail and the tab strip, then the page's own blocks. */
export function AgentFrame({
  agent,
  tab,
  children,
  onToggle,
  onPause,
  onNavigate,
}: AgentFrameProps) {
  const onLabel = useId();
  const status = STATUS[agent.status];
  return (
    <>
      <Breadcrumb
        items={[
          { label: t("p6.agentFrame.agents"), href: "#agents/overview" },
          { label: agent.name },
        ]}
      />
      <div style={HEADER}>
        <div style={WHO}>
          <AgentPortrait agent={agent.id} size={72} label={agent.name} />
          <div style={NAMES}>
            <div style={NAME_ROW}>
              <PageTitle surface="admin">{agent.name}</PageTitle>
              <Badge tone={status.tone}>{t(status.key)}</Badge>
            </div>
            <span style={ROLE}>{agent.role}</span>
          </div>
        </div>
        <div style={CONTROLS}>
          <span id={onLabel} style={ON}>
            {t("p6.agentFrame.on")}
          </span>
          <Switch
            surface="admin"
            checked={agent.on}
            onChange={(next) => onToggle?.(next)}
            labelledBy={onLabel}
          />
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onPause?.()}
          >
            {t("p6.agentFrame.pause")}
          </Button>
          <Button
            size="admin-40"
            variant="primary"
            href={`#agent/${agent.id}/talk`}
            onClick={navigateClick("talk", onNavigate)}
          >
            {t("p6.agentFrame.talkTo", { name: agent.name })}
          </Button>
        </div>
      </div>
      <UnderlineTabs
        label={t("p6.agentFrame.tabs.label")}
        items={tabItems(agent)}
        active={tab}
        onNavigate={(id, event) => onNavigate?.(id as AgentFrameTab, event)}
      />
      {children}
    </>
  );
}
