import type { TeamMember } from "@/features/company-team/teamModels";
import { resolveJobTitle } from "@/features/profile/lib/jobTitle";
import {
  resolveIdentityLabel,
  type UserProfileLookup,
} from "@/features/profile/lib/identity";
/** A team member's display name: profile first, then the directory name. */
export function memberName(member: TeamMember, profiles: UserProfileLookup) {
  return resolveIdentityLabel({
    pubkey: member.pubkey,
    fallbackName: member.fallbackName,
    profiles,
    isAgent: member.kind === "employee",
    ownerPubkey: profiles[member.pubkey]?.ownerPubkey ?? null,
  }).text;
}

/** A team member's job title, shown beside their name ("Scout · Chief of Staff"). */
export function memberJobTitle(
  member: TeamMember,
  profiles: UserProfileLookup,
) {
  return resolveJobTitle({
    profile: profiles[member.pubkey],
    positionTitle: member.position?.head.title,
    isOwner: member.role === "owner",
  });
}

/** "Name · Job title", or just the name when there is no title. */
export function memberOptionLabel(
  member: TeamMember,
  profiles: UserProfileLookup,
) {
  const title = memberJobTitle(member, profiles);
  const name = memberName(member, profiles);
  return title ? `${name} · ${title}` : name;
}
