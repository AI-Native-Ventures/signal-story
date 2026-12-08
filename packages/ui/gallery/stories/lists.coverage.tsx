import { Button } from "../../src/buttons/Button.tsx";
import { Breadcrumb } from "../../src/lists/Breadcrumb.tsx";
import { ChannelList, ChannelListGroup, ChannelListItem } from "../../src/lists/ChannelList.tsx";
import { Divider } from "../../src/lists/Divider.tsx";
import { MessageDay, MessageList, MessageMention, MessageRow } from "../../src/lists/MessageRow.tsx";
import { AgentPortrait } from "../../src/status/AgentPortrait.tsx";
import { Avatar } from "../../src/status/Avatar.tsx";
import { Badge } from "../../src/status/Badge.tsx";
import { Panel } from "../../src/surfaces/Panel.tsx";
import type { Story, StoryRef } from "../types.ts";
import { ADMIN_MAIN, CARD_INSET, PHONE_BODY, flexWidths } from "./lists.kit.tsx";

// Coverage task C2, lists family (ids start with `lists-breadcrumb`, `lists-channel`, `lists-message`,
// `lists-divider`): the breadcrumb trail, the channel list, the message row and the plain divider.
//
// Widths are layout rules worked out from the boards' own flex rules, never measured text:
// - the admin page column is 1144 wide;
// - admin/Channels: the main area is 1208 wide and holds the sidebar (`flex: 0 0 220`), the channel
//   (`flex: 3 1 420`, 24 padding) and the thread (`flex: 2 1 340`, 1px border, 8 padding) side by side;
// - the sidebar is 220 minus 12 padding on each side and its 1px right border: 195.
//
// Refs skipped until board batch 2 lands: the channel rows that end in a count pill (the board draws the pill 20
// high with 11px text, the library draws it 22 and 12 like the nav). Those rows have stories without a ref
// (`lists-channel-row-count`, `lists-channel-row-selected`); test/lists.spec.ts pins their geometry.

function ref(surface: StoryRef["surface"], board: string, selector: string, nth = 0): StoryRef {
  return { surface, board, selector, ...(nth ? { nth } : {}) };
}

const WHITE = "#FFFFFF";
const PAGE = "#FAFAFB";

/** The admin/Channels main area: sidebar, channel and thread side by side. */
const CHANNELS = flexWidths(1208, 0, [
  { grow: 0, basis: 220 },
  { grow: 3, basis: 420 },
  { grow: 2, basis: 340 },
]);
const SIDEBAR_ROW = 220 - 2 * 12 - 1;
/** A message row in the channel: the column minus 24 padding on each side. */
const CHANNEL_ROW = (CHANNELS[1] ?? 0) - 48;
/** A message row in the thread: the column minus its 1px border and 8 padding on each side. */
const THREAD_ROW = (CHANNELS[2] ?? 0) - 1 - 16;

const BREADCRUMB = 'div[style*="gap: 8px; font-size: 14px; font-weight: 700; color: #4B4B54"]';

const breadcrumbs: Story[] = [
  // admin/Application: links only, each followed by a "/" (the page title is the heading under it).
  {
    id: "lists-breadcrumb-trail",
    surface: "admin",
    width: ADMIN_MAIN,
    background: PAGE,
    interactive: true,
    ref: ref("admin", "Application", BREADCRUMB),
    render: () => (
      <Breadcrumb
        items={[
          { label: "Entrepreneurs", href: "#entrepreneurs" },
          { label: "Applications", href: "#applications" },
        ]}
      />
    ),
  },
  // admin/Agent: the page on screen is the last item, plain text.
  {
    id: "lists-breadcrumb-current",
    surface: "admin",
    width: ADMIN_MAIN,
    background: PAGE,
    interactive: true,
    ref: ref("admin", "Agent", BREADCRUMB),
    render: () => (
      <Breadcrumb
        items={[
          { label: "Agents", href: "#agents" },
          { label: "Designer" },
        ]}
      />
    ),
  },
  // admin/Job: three links.
  {
    id: "lists-breadcrumb-three",
    surface: "admin",
    width: ADMIN_MAIN,
    background: PAGE,
    interactive: true,
    ref: ref("admin", "Job", BREADCRUMB),
    render: () => (
      <Breadcrumb
        items={[
          { label: "Agents", href: "#agents" },
          { label: "Designer", href: "#designer" },
          { label: "Work", href: "#work" },
        ]}
      />
    ),
  },
];

const SIDEBAR = "#FFFFFF";

const channels: Story[] = [
  // admin/Channels "Threads waiting for you": the boxed summary row with a soft red count.
  {
    id: "lists-channel-summary",
    surface: "admin",
    width: SIDEBAR_ROW,
    background: SIDEBAR,
    ref: ref("admin", "Channels", 'a[href="Threads.dc.html"][style*="height: 38px"]'),
    render: () => (
      <ChannelList>
        <ChannelListItem kind="summary" href="#threads" count={4}>
          Threads waiting for you
        </ChannelListItem>
      </ChannelList>
    ),
  },
  // A channel with nothing new: medium weight, no count.
  {
    id: "lists-channel-row",
    surface: "admin",
    width: SIDEBAR_ROW,
    background: SIDEBAR,
    ref: ref("admin", "Channels", 'a:has(> span:text-is("outreach"))'),
    render: () => (
      <ChannelList>
        <ChannelListItem href="#outreach">outreach</ChannelListItem>
      </ChannelList>
    ),
  },
  // The agent rows: a 24 portrait, the name and a status dot (online, standing by, needs attention).
  {
    id: "lists-channel-agent-online",
    surface: "admin",
    width: SIDEBAR_ROW,
    background: SIDEBAR,
    ref: ref("admin", "Channels", 'a:has(> span[aria-label="Scout"])'),
    render: () => (
      <ChannelList>
        <ChannelListItem kind="agent" href="#scout" agent="scout" status="success" statusLabel="Online">
          Scout
        </ChannelListItem>
      </ChannelList>
    ),
  },
  {
    id: "lists-channel-agent-standing-by",
    surface: "admin",
    width: SIDEBAR_ROW,
    background: SIDEBAR,
    ref: ref("admin", "Channels", 'a:has(> span[aria-label="Messenger"])'),
    render: () => (
      <ChannelList>
        <ChannelListItem kind="agent" href="#messenger" agent="messenger" status="muted" statusLabel="Standing by">
          Messenger
        </ChannelListItem>
      </ChannelList>
    ),
  },
  {
    id: "lists-channel-agent-attention",
    surface: "admin",
    width: SIDEBAR_ROW,
    background: SIDEBAR,
    ref: ref("admin", "Channels", 'a:has(> span[aria-label="Designer"])'),
    render: () => (
      <ChannelList>
        <ChannelListItem kind="agent" href="#designer" agent="designer" status="danger" statusLabel="Needs attention">
          Designer
        </ChannelListItem>
      </ChannelList>
    ),
  },
  // The PEOPLE group's row: a 36 square avatar with initials and the name.
  {
    id: "lists-channel-person",
    surface: "admin",
    width: SIDEBAR_ROW,
    background: SIDEBAR,
    ref: ref("admin", "Channels", 'a:has(> span:text-is("EM"))'),
    render: () => (
      <ChannelList>
        <ChannelListItem kind="person" href="#edmund" initials="EM">
          Edmund M.
        </ChannelListItem>
      </ChannelList>
    ),
  },
  // The group label alone (an empty group draws only its label).
  {
    id: "lists-channel-group-label",
    surface: "admin",
    width: SIDEBAR_ROW,
    background: SIDEBAR,
    ref: ref("admin", "Channels", 'span[style*="padding: 14px 10px 4px"]'),
    render: () => (
      <ChannelList>
        <ChannelListGroup label="Agents">{null}</ChannelListGroup>
      </ChannelList>
    ),
  },
  // No ref: the rows with a count pill (waiting for board batch 2, which moves the board's pill to 22 and 12).
  {
    id: "lists-channel-row-count",
    surface: "admin",
    width: SIDEBAR_ROW,
    background: SIDEBAR,
    render: () => (
      <ChannelList>
        <ChannelListItem href="#today" unread={2}>
          today
        </ChannelListItem>
      </ChannelList>
    ),
  },
  {
    id: "lists-channel-row-selected",
    surface: "admin",
    width: SIDEBAR_ROW,
    background: SIDEBAR,
    render: () => (
      <ChannelList>
        <ChannelListItem href="#previews" selected unread={3}>
          previews
        </ChannelListItem>
      </ChannelList>
    ),
  },
  // The whole sidebar for the interaction tests (links, current page, counts in the names).
  {
    id: "lists-channel-sidebar",
    surface: "admin",
    width: SIDEBAR_ROW,
    background: SIDEBAR,
    render: () => (
      <ChannelList label="Channels">
        <ChannelListItem kind="summary" href="#threads" count={4}>
          Threads waiting for you
        </ChannelListItem>
        <ChannelListItem href="#today" unread={2}>
          today
        </ChannelListItem>
        <ChannelListItem href="#outreach">outreach</ChannelListItem>
        <ChannelListItem href="#previews" selected unread={3}>
          previews
        </ChannelListItem>
        <ChannelListGroup label="Agents">
          <ChannelListItem kind="agent" href="#scout" agent="scout" status="success" statusLabel="Online">
            Scout
          </ChannelListItem>
          <ChannelListItem kind="agent" href="#messenger" agent="messenger" status="muted" statusLabel="Standing by">
            Messenger
          </ChannelListItem>
        </ChannelListGroup>
        <ChannelListGroup label="People">
          <ChannelListItem kind="person" href="#edmund" initials="EM">
            Edmund M.
          </ChannelListItem>
        </ChannelListGroup>
      </ChannelList>
    ),
  },
];

const ROW = 'div[style*="border: 1px solid transparent"]';

const mention = (name: string) => <MessageMention>{name}</MessageMention>;

const messages: Story[] = [
  // The thread's day label: a neutral badge. As wide as its text, like the flex item it is on the board.
  {
    id: "lists-message-day",
    surface: "admin",
    width: CHANNEL_ROW,
    background: PAGE,
    ref: ref("admin", "Channels", 'div[style*="align-self: center"][style*="padding: 3px 10px"]'),
    render: () => (
      <div style={{ display: "flex", width: "fit-content" }}>
        <MessageDay>Today</MessageDay>
      </div>
    ),
  },
  // Status badge, one reply and a note.
  {
    id: "lists-message-reply",
    surface: "admin",
    width: CHANNEL_ROW,
    background: PAGE,
    interactive: true,
    ref: ref("admin", "Channels", `${ROW}:has(> span[aria-label="Scout"])`),
    render: () => (
      <MessageRow
        avatar={<AgentPortrait agent="scout" size={36} />}
        author="Scout"
        time="08:45"
        status={<Badge tone="info">Building</Badge>}
        replies={{ count: 1, href: "#thread" }}
        note="Designer picked it up"
      >
        Jozi Glass said Build it. Her Facebook page has prices and 12 photos. {mention("@Designer")}
      </MessageRow>
    ),
  },
  // Done badge, two replies and a note.
  {
    id: "lists-message-replies",
    surface: "admin",
    width: CHANNEL_ROW,
    background: PAGE,
    interactive: true,
    ref: ref("admin", "Channels", `${ROW}:has(> span[aria-label="Support"])`),
    render: () => (
      <MessageRow
        avatar={<AgentPortrait agent="support" size={36} />}
        author="Support"
        time="08:20"
        status={<Badge tone="success">Done</Badge>}
        replies={{ count: 2, href: "#thread" }}
        note="Designer: done, 3 minutes"
      >
        Corner Bakery wants new cake prices before she pays. {mention("@Designer")} can you change them?
      </MessageRow>
    ),
  },
  // The "Needs you" look: peach row, accent hairline, 14 at the sides.
  {
    id: "lists-message-needs-you",
    surface: "admin",
    width: CHANNEL_ROW,
    background: PAGE,
    interactive: true,
    ref: ref("admin", "Channels", 'div[style*="background: #FFF1E7"][style*="border: 1px solid #FFD2B0"]:has(> span[aria-label="Designer"])'),
    render: () => (
      <MessageRow
        avatar={<AgentPortrait agent="designer" size={36} />}
        author="Designer"
        time="09:01"
        needsYou
        status={<Badge tone="danger">Needs you</Badge>}
        replies={{ count: 4, href: "#thread" }}
        note="Last reply from Designer, 2 min ago"
      >
        Held back: Zodwa Hair Studio. Two photos may show another business.
      </MessageRow>
    ),
  },
  // A badge and a note, no replies.
  {
    id: "lists-message-sent",
    surface: "admin",
    width: CHANNEL_ROW,
    background: PAGE,
    ref: ref("admin", "Channels", `${ROW}:has(> span[aria-label="Designer"])`),
    render: () => (
      <MessageRow
        avatar={<AgentPortrait agent="designer" size={36} />}
        author="Designer"
        time="09:38"
        status={<Badge tone="success">Sent</Badge>}
        note="Sent to the owner at 09:40"
      >
        Mpho Catering is ready. 4 pages and 7 posts.
      </MessageRow>
    ),
  },
  // The thread column: no footer.
  {
    id: "lists-message-thread",
    surface: "admin",
    width: THREAD_ROW,
    background: WHITE,
    ref: ref("admin", "Channels", `${ROW}:has(> span[aria-label="Designer"])`, 1),
    render: () => (
      <MessageRow avatar={<AgentPortrait agent="designer" size={36} />} author="Designer" time="09:01">
        Held back: Zodwa Hair Studio. Two photos may show another business.
      </MessageRow>
    ),
  },
  // The owner's own message: initials in a 28 circle.
  {
    id: "lists-message-initials",
    surface: "admin",
    width: THREAD_ROW,
    background: WHITE,
    ref: ref("admin", "Channels", `${ROW}:has(> span[style*="border-radius: 14px"])`),
    render: () => (
      <MessageRow avatar={<Avatar initials="BP" size={28} tone="peach" />} author="You" time="09:20">
        Use the ones from her Facebook page.
      </MessageRow>
    ),
  },
  // A message with a question and its buttons under the text.
  {
    id: "lists-message-question",
    surface: "admin",
    width: THREAD_ROW,
    background: WHITE,
    interactive: true,
    ref: ref("admin", "Channels", `${ROW}:has(> span[aria-label="Designer"])`, 3),
    render: () => (
      <MessageRow
        avatar={<AgentPortrait agent="designer" size={36} />}
        author="Designer"
        time="09:44"
        extra={
          <Panel surface="admin" tone="outlined" gap={10}>
            <span style={{ fontSize: 14, fontWeight: 700 }}>Send this preview to the owner?</span>
            <div style={{ display: "flex", gap: 8 }}>
              <Button size="admin-40" variant="primary" href="#approve">
                Approve
              </Button>
              <Button size="admin-34" variant="secondary" href="#look">
                Look first
              </Button>
            </div>
          </Panel>
        }
      >
        Rebuilt with her own photos. All 5 checks pass.
      </MessageRow>
    ),
  },
  // A thread for the interaction tests: one article per message, the replies link a separate stop.
  {
    id: "lists-message-live-thread",
    surface: "admin",
    width: CHANNEL_ROW,
    background: PAGE,
    interactive: true,
    render: () => (
      <MessageList label="previews">
        <MessageDay>Today</MessageDay>
        <MessageRow
          avatar={<AgentPortrait agent="scout" size={36} />}
          author="Scout"
          time="08:45"
          dateTime="2026-12-08T08:45"
          status={<Badge tone="info">Building</Badge>}
          replies={{ count: 1, href: "#reply-one" }}
          note="Designer picked it up"
        >
          Jozi Glass said Build it.
        </MessageRow>
        <MessageRow
          avatar={<AgentPortrait agent="designer" size={36} />}
          author="Designer"
          time="09:01"
          dateTime="2026-12-08T09:01"
          needsYou
          status={<Badge tone="danger">Needs you</Badge>}
          replies={{ count: 4, href: "#reply-many" }}
        >
          Held back: Zodwa Hair Studio.
        </MessageRow>
      </MessageList>
    ),
  },
];

const dividers: Story[] = [
  // client/Invoice: a hairline in a card (350 minus 16 padding and 1.5 border on each side is 316).
  {
    id: "lists-divider-client-invoice",
    surface: "phone",
    width: PHONE_BODY - 2 * (16 + 1),
    background: WHITE,
    ref: ref("client", "Invoice", 'div[style="height: 1px; background: #E2E2E7"]'),
    render: () => <Divider />,
  },
  // admin/Payments: the same line in the second card (`flex: 2 1 340` next to `flex: 3 1 520`, 20 padding, 1 border).
  {
    id: "lists-divider-admin-payments",
    surface: "admin",
    width:
      (flexWidths(ADMIN_MAIN, 16, [
        { grow: 3, basis: 520 },
        { grow: 2, basis: 340 },
      ])[1] ?? 0) - CARD_INSET,
    background: WHITE,
    ref: ref("admin", "Payments", 'div[style="height: 1px; background: #E2E2E7"]'),
    render: () => <Divider />,
  },
];

export const coverageStories: Story[] = [...breadcrumbs, ...channels, ...messages, ...dividers];
