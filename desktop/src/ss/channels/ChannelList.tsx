import { t } from "@signal-story/i18n";
import {
  Button,
  ChannelList as LibraryChannelList,
  ChannelListGroup,
  ChannelListItem,
  type DotTone,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { AgentStatus, ChannelsVm } from "./ChannelsScreen.vm.ts";

// The channel sidebar (220 wide): the title and New, the "Threads waiting for you" row, the channels, the agents with a
// status dot and the people. The rows are the library's ChannelList; the box, the title row and the New button are here.

const SIDE: CSSProperties = {
  flex: "0 0 220px",
  boxSizing: "border-box",
  padding: "var(--ss-space-20) var(--ss-space-12)",
  borderRight: "var(--ss-border-hairline)",
  background: "var(--ss-color-surface)",
};
const HEAD: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  padding: "0 var(--ss-space-10) var(--ss-space-8)",
  // The board's sidebar is a column with 4 between its blocks, so the first row starts 4 under the title row.
  marginBottom: "var(--ss-space-4)",
};
const TITLE: CSSProperties = {
  fontSize: "var(--ss-type-title-md-size)",
  fontWeight: "var(--ss-type-title-md-weight)",
};

const DOT: Record<AgentStatus, { tone: DotTone; key: string }> = {
  running: { tone: "success", key: "p6.channels.status.running" },
  idle: { tone: "muted", key: "p6.channels.status.idle" },
  needs_person: { tone: "danger", key: "p6.channels.status.needsPerson" },
};

export function ChannelsSidebar({ vm }: { vm: ChannelsVm }) {
  return (
    <aside style={SIDE}>
      <div style={HEAD}>
        <span style={TITLE}>{t("p6.channels.title")}</span>
        <Button size="admin-34" variant="secondary" href="#channels/new">
          {t("p6.channels.new")}
        </Button>
      </div>
      <LibraryChannelList>
        <ChannelListItem
          kind="summary"
          href="#channels/threads"
          count={vm.waitingCount}
        >
          {t("p6.channels.waiting")}
        </ChannelListItem>
        {vm.channels.map((channel) => (
          <ChannelListItem
            key={channel.slug}
            href={`#channels/${channel.slug}`}
            selected={channel.slug === vm.activeSlug}
            unread={channel.needsCount}
          >
            {channel.name}
          </ChannelListItem>
        ))}
        <ChannelListGroup label={t("p6.channels.agents")}>
          {vm.agents.map((agent) => (
            <ChannelListItem
              key={agent.slug}
              kind="agent"
              agent={agent.slug}
              status={DOT[agent.status].tone}
              statusLabel={t(DOT[agent.status].key)}
              href={`#agents/${agent.slug}`}
            >
              {agent.name}
            </ChannelListItem>
          ))}
        </ChannelListGroup>
        <ChannelListGroup label={t("p6.channels.people")}>
          {vm.people.map((person) => (
            <ChannelListItem
              key={person.initials}
              kind="person"
              initials={person.initials}
              href="#settings/people"
            >
              {person.name}
            </ChannelListItem>
          ))}
        </ChannelListGroup>
      </LibraryChannelList>
    </aside>
  );
}
