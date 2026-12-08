import { Plus } from "lucide-react";

import type { TeamMember } from "@/features/company-team/teamModels";
import { EmployeeAvatar } from "@/features/company-team/ui/EmployeeAvatar";
import { ProfileAvatar } from "@/features/profile/ui/ProfileAvatar";
import type {
  FunctionId,
  FunctionSlotView,
} from "@/features/cofounder/cofounderRecords";

import type { ProfileLookup } from "./companyMapTypes";

export function fullName(member: TeamMember, profiles: ProfileLookup): string {
  return (
    profiles[member.pubkey.toLowerCase()]?.displayName?.trim() ||
    member.managedAgent?.name?.trim() ||
    member.fallbackName?.trim() ||
    "Company agent"
  );
}

export function slotForFunction(
  functionId: FunctionId,
  slots: FunctionSlotView[],
): FunctionSlotView {
  return (
    slots.find((slot) => slot.functionId === functionId) ?? {
      functionId,
      state: "empty",
      leadPubkey: null,
    }
  );
}

export function MapDoer({
  className,
  member,
  name,
  avatarUrl,
  fallbackInstance,
  pubkey,
  scout = false,
  owner = false,
}: {
  className: string;
  member?: TeamMember;
  name?: string;
  avatarUrl?: string | null;
  fallbackInstance?: string | null;
  pubkey?: string;
  scout?: boolean;
  owner?: boolean;
}) {
  if (owner) {
    return (
      <ProfileAvatar
        avatarUrl={avatarUrl ?? null}
        className={className}
        initialsLabel={name}
        label={name ?? "Company owner"}
        pubkey={pubkey ?? member?.pubkey ?? null}
        shape="circle"
      />
    );
  }
  if (scout) {
    return (
      <EmployeeAvatar
        className={className}
        name="Scout"
        pubkey={pubkey ?? member?.pubkey ?? null}
      />
    );
  }
  if (member) {
    const display = name ?? "Company agent";
    return member.kind === "employee" ? (
      <EmployeeAvatar
        className={className}
        instance={member.managedAgent?.avatarUrl ?? fallbackInstance}
        name={display}
        personaId={member.managedAgent?.personaId}
        profile={fallbackInstance ? null : avatarUrl}
        pubkey={member.pubkey}
      />
    ) : (
      <ProfileAvatar
        avatarUrl={avatarUrl ?? null}
        className={className}
        label={display}
        pubkey={member.pubkey ?? null}
        shape="circle"
      />
    );
  }
  return (
    <span aria-hidden="true" className={`${className} company-map-plus`}>
      <Plus size={24} strokeWidth={2.2} />
    </span>
  );
}

export function NeedsBadge({
  count,
  testId,
}: {
  count: number;
  testId: string;
}) {
  return count > 0 ? (
    <span className="company-map-needs-badge" data-testid={testId}>
      {count}
    </span>
  ) : null;
}
