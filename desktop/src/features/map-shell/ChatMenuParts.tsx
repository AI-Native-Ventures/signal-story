import { LockKeyhole, Plus } from "lucide-react";

import { EmployeeAvatar } from "@/features/company-team/ui/EmployeeAvatar";
import { ProfileAvatar } from "@/features/profile/ui/ProfileAvatar";
import type { Channel, Profile } from "@/shared/api/types";

/** Small pieces shared by the map layout's Channels and Chats menus. */

export function ChatBubbleIcon() {
  return (
    <svg
      aria-hidden="true"
      fill="none"
      stroke="currentColor"
      strokeLinecap="round"
      strokeLinejoin="round"
      strokeWidth="2.1"
      viewBox="0 0 24 24"
    >
      <path d="M4 5h16v11H9l-5 4z" />
    </svg>
  );
}

export function RoomIconGlyph() {
  return (
    <svg
      aria-hidden="true"
      fill="none"
      stroke="currentColor"
      strokeLinecap="round"
      strokeLinejoin="round"
      strokeWidth="2.1"
      viewBox="0 0 24 24"
    >
      <circle cx="9" cy="9" r="3" />
      <path d="M3.5 19a5.5 5.5 0 0 1 11 0" />
      <circle cx="17" cy="10" r="2.4" />
      <path d="M16 14.6a4.5 4.5 0 0 1 4.5 4.4" />
    </svg>
  );
}

export function RemoveIcon() {
  return (
    <svg
      aria-hidden="true"
      fill="none"
      height="14"
      stroke="currentColor"
      strokeLinecap="round"
      strokeWidth="1.8"
      viewBox="0 0 16 16"
      width="14"
    >
      <path d="M4 4l8 8M12 4l-8 8" />
    </svg>
  );
}

export function GroupHeading({
  action,
  children,
}: {
  /** A control on the heading's own line, at the right edge. It adds no row. */
  action?: React.ReactNode;
  children: React.ReactNode;
}) {
  const heading = <h2 className="map-shell-group-heading">{children}</h2>;
  if (!action) return heading;
  return (
    <div className="map-shell-group-heading-row">
      {heading}
      {action}
    </div>
  );
}

/**
 * The sidebar's "+" beside a section title: same icon, and its label is both
 * the tooltip and the accessible name.
 */
export function HeadingPlusButton({
  label,
  onClick,
  testId,
}: {
  label: string;
  onClick: () => void;
  testId: string;
}) {
  return (
    <button
      aria-label={label}
      className="map-shell-heading-plus"
      data-testid={testId}
      onClick={onClick}
      title={label}
      type="button"
    >
      <Plus aria-hidden="true" />
    </button>
  );
}

export function DirectMessageIcon({
  channel,
  currentPubkey,
  profile,
  participants,
}: {
  channel: Channel;
  currentPubkey?: string;
  profile?: Profile;
  participants:
    | Array<{
        avatarUrl: string | null;
        isAgent?: boolean;
        label: string;
        pubkey: string;
      }>
    | undefined;
}) {
  const participant = participants?.[0];
  if (!participant) {
    return (
      <span aria-hidden="true" className="map-shell-icon-tile">
        <ChatBubbleIcon />
      </span>
    );
  }

  if (participant.isAgent) {
    return (
      <EmployeeAvatar
        className="map-shell-person-avatar"
        name={participant.label}
        profile={participant.avatarUrl}
        pubkey={participant.pubkey}
        testId={`map-shell-dm-avatar-${channel.id}`}
      />
    );
  }

  return (
    <ProfileAvatar
      avatarUrl={participant.avatarUrl}
      className="map-shell-person-avatar"
      label={participant.label}
      pubkey={participant.pubkey || currentPubkey || profile?.pubkey}
      testId={`map-shell-dm-avatar-${channel.id}`}
    />
  );
}

/** The picture of a teammate who has no chat yet. */
export function TeammateIcon({
  isAgent,
  label,
  profileAvatarUrl,
  pubkey,
}: {
  isAgent: boolean;
  label: string;
  profileAvatarUrl: string | null;
  pubkey: string;
}) {
  return isAgent ? (
    <EmployeeAvatar
      className="map-shell-person-avatar"
      name={label}
      profile={profileAvatarUrl}
      pubkey={pubkey}
    />
  ) : (
    <ProfileAvatar
      avatarUrl={profileAvatarUrl}
      className="map-shell-person-avatar"
      label={label}
      pubkey={pubkey}
    />
  );
}

export function RoomIcon({ channel }: { channel: Channel }) {
  return (
    <span
      aria-hidden="true"
      className="map-shell-icon-tile"
      data-private={channel.visibility === "private" ? "true" : undefined}
    >
      {channel.visibility === "private" ? <LockKeyhole /> : <RoomIconGlyph />}
    </span>
  );
}
