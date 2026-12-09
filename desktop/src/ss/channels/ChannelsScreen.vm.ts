// The view model for admin/Channels: the channel list beside the feed of one channel and, when a thread is open, the
// thread. Plain data only (the fixture ui-refs/fixtures/admin/Channels.json is this object).

/** The seven agents, as the library names them. */
export type AgentSlug =
  | "scout"
  | "designer"
  | "support"
  | "messenger"
  | "publisher"
  | "bookkeeper"
  | "success";

/** What the dot beside an agent in the list says: working, resting, or waiting for a person. */
export type AgentStatus = "running" | "idle" | "needs_person";

/** The chip on a feed item. */
export type FeedState = "done" | "building" | "needs_you" | "sent";

/** Who wrote a message: an agent (a proper name, so it comes from the data) or a person at the company. */
export type Author =
  | { kind: "agent"; slug: AgentSlug; name: string }
  | { kind: "you"; name: string; initials: string };

/** A message is a run of plain text and @names. A mention carries the name without the "@". */
export type TextPart = { text: string } | { mention: string };

export type ChannelRow = {
  slug: string;
  name: string;
  /** Threads in the channel that wait for you. Zero draws no count. */
  needsCount: number;
};

export type AgentRow = { slug: AgentSlug; name: string; status: AgentStatus };

export type PersonRow = { initials: string; name: string };

/** Who is in the open channel, as drawn at the top right of the feed. */
export type Member =
  | { kind: "agent"; slug: AgentSlug; name: string }
  | { kind: "owner"; initials: string; name: string }
  | { kind: "person"; initials: string; name: string };

export type FeedItem = {
  id: string;
  author: Author;
  /** When it was sent, as an ISO time with Z. The screen shows it in Africa/Johannesburg. */
  at: string;
  parts: TextPart[];
  state: FeedState;
  /** Replies under it. Zero or missing draws no link. */
  replies?: number;
  /** The muted line at the end of the footer ("Designer: done, 3 minutes"). It arrives as words. */
  note?: string;
};

export type ThreadAsk = {
  id: string;
  /** "Send this preview to the owner?" */
  question: string;
  /** Where "Look first" goes: the preview to open before saying yes. */
  lookHref: string;
};

export type ThreadMessage = {
  id: string;
  author: Author;
  at: string;
  parts: TextPart[];
  /** The open question under the message, with Approve and Look first. */
  ask?: ThreadAsk;
};

export type ThreadLink = { label: string; href: string };

export type ThreadVm = {
  id: string;
  title: string;
  state: FeedState;
  links: ThreadLink[];
  messages: ThreadMessage[];
};

export type ChannelsVm = {
  /** The red count on the "Needs a person" row of the admin nav. */
  needsCount: number;
  channels: ChannelRow[];
  /** The number on the "Threads waiting for you" row. */
  waitingCount: number;
  agents: AgentRow[];
  people: PersonRow[];
  /** The channel on screen. */
  activeSlug: string;
  members: Member[];
  feed: FeedItem[];
  open?: ThreadVm;
};

const ZONE = "Africa/Johannesburg";

const clock = new Intl.DateTimeFormat("en-GB", {
  timeZone: ZONE,
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
});

/** "2026-12-09T06:20:00Z" as "08:20": the time of day in Africa/Johannesburg, 24 hours, two digits each. */
export function formatFeedTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return clock.format(date);
}

/** The channels that have something waiting, in list order, as [slug, count] pairs. */
export function channelsNeedingYou(vm: ChannelsVm): [string, number][] {
  return vm.channels
    .filter((channel) => channel.needsCount > 0)
    .map((channel) => [channel.slug, channel.needsCount]);
}
