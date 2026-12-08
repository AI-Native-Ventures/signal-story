import { t } from "@signal-story/i18n";
import { type ReactNode, useId } from "react";
import { type AgentName, AgentPortrait } from "../status/AgentPortrait.tsx";
import { Avatar } from "../status/Avatar.tsx";
import { Badge } from "../status/Badge.tsx";
import { Count } from "../status/Count.tsx";
import { Dot, type DotTone } from "../status/Dot.tsx";

export type ChannelListProps = {
  /** The name of the landmark. Defaults to "Channels". */
  label?: string;
  children: ReactNode;
};

/**
 * The channel sidebar's list: a navigation landmark holding a list of links. Put `ChannelListItem` and
 * `ChannelListGroup` inside. The sidebar's own box (220 wide, header and "New" link) belongs to the page.
 */
export function ChannelList({ label, children }: ChannelListProps) {
  return (
    <nav className="ss-channel-list" aria-label={label ?? t("lists.channels.label")}>
      <ul className="ss-channel-list__items">{children}</ul>
    </nav>
  );
}

export type ChannelListGroupProps = {
  /** The group's heading, for example "Agents". Drawn in capitals; it also names the group's list. */
  label: string;
  children: ReactNode;
};

/** A labelled run of rows inside a `ChannelList` (the AGENTS and PEOPLE groups). */
export function ChannelListGroup({ label, children }: ChannelListGroupProps) {
  const labelId = useId();
  return (
    <li className="ss-channel-group">
      <span className="ss-channel-group__label">
        <span id={labelId} className="ss-channel-group__text">
          {label}
        </span>
      </span>
      <ul className="ss-channel-list__items" aria-labelledby={labelId}>
        {children}
      </ul>
    </li>
  );
}

type ItemCommon = {
  href: string;
  /** The name of the channel, agent or person. */
  children: string;
};

export type ChannelListItemProps =
  | (ItemCommon & {
      /** A "#" channel: 34 high, name and an optional count. */
      kind?: "channel";
      /** This channel is the page on screen: `aria-current="page"`, peach row, bold name. */
      selected?: boolean;
      /** New messages. Above 0 the name turns bold and the count shows at the end; the link's name says it once ("today, 2"). */
      unread?: number;
    })
  | (ItemCommon & {
      /** The "Threads waiting for you" row: 38 high, boxed, bold, with a soft red count. */
      kind: "summary";
      count: number;
    })
  | (ItemCommon & {
      /** An agent: 36 high, a 24 portrait, the name and a status dot. */
      kind: "agent";
      agent: AgentName;
      status: DotTone;
      /** The status in words ("Online"): the dot's colour alone must not carry it. */
      statusLabel: string;
    })
  | (ItemCommon & {
      /** A person: 36 high, a square avatar with initials and the name. */
      kind: "person";
      initials: string;
    });

/** One row of the channel list: always a link. The count is announced once, inside the link's name. */
export function ChannelListItem(props: ChannelListItemProps) {
  const kind = props.kind ?? "channel";
  const name = props.children;
  let content: ReactNode;
  let ariaLabel: string | undefined;
  let selected = false;
  let bold = false;

  if (props.kind === "summary") {
    bold = true;
    ariaLabel = t("lists.channels.withCount", { label: name, count: props.count });
    content = (
      <>
        {name}
        <Badge tone="danger">{props.count}</Badge>
      </>
    );
  } else if (props.kind === "agent") {
    content = (
      <>
        <AgentPortrait agent={props.agent} size={24} decorative />
        <span className="ss-channel-item__name">{name}</span>
        <Dot tone={props.status} label={props.statusLabel} />
      </>
    );
  } else if (props.kind === "person") {
    content = (
      <>
        <span aria-hidden="true" className="ss-channel-item__avatar">
          <Avatar initials={props.initials} size={36} shape="square" />
        </span>
        {name}
      </>
    );
  } else {
    const unread = props.unread ?? 0;
    selected = props.selected ?? false;
    bold = selected || unread > 0;
    if (unread > 0) ariaLabel = t("lists.channels.withCount", { label: name, count: unread });
    content = (
      <>
        <span className="ss-channel-item__hash" aria-hidden="true">
          #
        </span>
        <span className="ss-channel-item__name">{name}</span>
        {unread > 0 ? <Count value={unread} tone="ink" /> : null}
      </>
    );
  }

  return (
    <li className="ss-channel-list__row">
      <a
        className="ss-channel-item"
        data-kind={kind}
        data-selected={selected ? "true" : undefined}
        data-bold={bold ? "true" : undefined}
        href={props.href}
        aria-label={ariaLabel}
        aria-current={selected ? "page" : undefined}
      >
        {content}
      </a>
    </li>
  );
}
