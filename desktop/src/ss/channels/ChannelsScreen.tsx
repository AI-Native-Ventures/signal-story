import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AgentPortrait,
  Avatar,
  MessageDay,
  MessageList,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { ChannelsSidebar } from "./ChannelList.tsx";
import type { ChannelsVm, Member } from "./ChannelsScreen.vm.ts";
import { Composer } from "./Composer.tsx";
import { FeedCard } from "./FeedCard.tsx";
import { ThreadPanel } from "./ThreadPanel.tsx";

// admin/Channels: the nav, the channel sidebar, the feed of one channel and the thread beside it. The three columns fill
// the page edge to edge, so this page is the nav beside its own <main> (the AdminShell page is padded, this board is not).
// Library components for every row; the columns and their headers are drawn here from tokens and layout sizes.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow.

export type ChannelsScreenProps = {
  vm: ChannelsVm;
  /** Approve the open question in the thread. See ThreadPanel for how the button locks. */
  onApprove?: (askId: string) => Promise<void> | void;
  /** A message typed in the channel's box. */
  onSend?: (text: string) => void;
  /** A reply typed in the thread's box. */
  onReply?: (text: string) => void;
};

const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  minHeight: 940,
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const MAIN: CSSProperties = {
  flex: "999 1 560px",
  minWidth: 0,
  minHeight: 940,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "stretch",
};
const CENTER: CSSProperties = {
  flex: "3 1 420px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  background: "var(--ss-color-page)",
};
const BAR: CSSProperties = {
  padding: "var(--ss-space-18) var(--ss-space-24)",
  borderBottom: "var(--ss-border-hairline)",
  background: "var(--ss-color-surface)",
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-10)",
};
const NAME: CSSProperties = {
  fontSize: "var(--ss-type-title-md-size)",
  fontWeight: "var(--ss-type-title-md-weight)",
};
const HASH: CSSProperties = { color: "var(--ss-color-muted)" };
const MEMBERS: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-6)",
};
const FEED: CSSProperties = {
  flex: 1,
  padding: "var(--ss-space-16) var(--ss-space-24)",
};
const FOOT: CSSProperties = {
  padding: "var(--ss-space-14) var(--ss-space-24) var(--ss-space-20)",
  borderTop: "var(--ss-border-hairline)",
  background: "var(--ss-color-surface)",
};

function MemberPicture({ member }: { member: Member }) {
  if (member.kind === "agent") {
    return <AgentPortrait agent={member.slug} size={28} label={member.name} />;
  }
  if (member.kind === "owner") {
    return (
      <Avatar
        initials={member.initials}
        size={28}
        tone="peach"
        label={member.name}
      />
    );
  }
  return (
    <Avatar
      initials={member.initials}
      size={36}
      shape="square"
      label={member.name}
    />
  );
}

export function ChannelsScreen({
  vm,
  onApprove,
  onSend,
  onReply,
}: ChannelsScreenProps) {
  const channel = vm.channels.find((row) => row.slug === vm.activeSlug);
  const name = channel?.name ?? vm.activeSlug;
  return (
    <div style={ROOT}>
      <AdminNav active="channels" counts={{ needs: vm.needsCount }} />
      <main style={MAIN}>
        <ChannelsSidebar vm={vm} />
        <section style={CENTER}>
          <div style={BAR}>
            <span style={NAME}>
              <span style={HASH}>#</span> {name}
            </span>
            {/* biome-ignore lint/a11y/useSemanticElements: a row of pictures named as one group; a fieldset brings a border and legend the board does not draw */}
            <span
              style={MEMBERS}
              role="group"
              aria-label={t("p6.channels.members")}
            >
              {vm.members.map((member) => (
                <MemberPicture
                  key={`${member.kind}-${member.name}`}
                  member={member}
                />
              ))}
            </span>
          </div>
          <div style={FEED}>
            <MessageList label={`#${name}`}>
              <MessageDay>{t("p6.channels.today")}</MessageDay>
              {vm.feed.map((item) => (
                <FeedCard key={item.id} item={item} />
              ))}
            </MessageList>
          </div>
          <div style={FOOT}>
            <Composer
              placeholder={t("p6.channels.composer.placeholder", {
                channel: name,
              })}
              onSend={onSend}
            />
          </div>
        </section>
        {vm.open ? (
          <ThreadPanel
            thread={vm.open}
            onApprove={onApprove}
            onReply={onReply}
          />
        ) : null}
      </main>
    </div>
  );
}
