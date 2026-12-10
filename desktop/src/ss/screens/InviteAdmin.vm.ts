/** The three roles an admin can be invited as (the server's `everything`, `run_the_day`, `see_money`). */
export type InviteRole = "everything" | "run_the_day" | "see_money";

/** The roles in the order the board draws their pills. */
export const INVITE_ROLES: readonly InviteRole[] = [
  "everything",
  "run_the_day",
  "see_money",
];

/** What "Send the invite" hands over. `expireDays` is the text in the field, as typed (a whole number from 1 to 30). */
export type InviteAdminDraft = {
  name: string;
  email: string;
  role: InviteRole;
  expireDays: string;
};

/** The two permissions the dialog shows. Permissions come only from the role, so these are read, never set. */
export type RolePermissions = {
  approveDailyList: boolean;
  changeInstructions: boolean;
};

/** The fewest days an invite may work for, as the server accepts them. */
export const MIN_INVITE_DAYS = 1;
/** The most days an invite may work for, as the server accepts them. */
export const MAX_INVITE_DAYS = 30;

/** The Invite a person dialog: the draft it starts with, the nav count, and a message from the server to show under the email. */
export type InviteAdminVm = InviteAdminDraft & {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  /** What each role allows, from the server's role table (`GET /api/ss/roles`). The switches follow the picked role. */
  rolePermissions: Record<InviteRole, RolePermissions>;
  /** For example "That person is already an admin." (the server's words), shown under the email field. */
  emailError?: string;
  /** For example "Use a name of 1 to 100 characters." (the server's words), shown under the name field. */
  nameError?: string;
};

/** Looks like `name@domain.tld`: the same bar the server uses to keep typos out. It checks again. */
export function looksLikeEmail(text: string): boolean {
  return /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(text.trim());
}

/** What a person typed in the days field as a whole number of days from 1 to 30, null when it is anything else. */
export function parseDays(text: string): number | null {
  const digits = text.trim();
  if (!/^\d{1,3}$/.test(digits)) return null;
  const days = Number(digits);
  return days >= MIN_INVITE_DAYS && days <= MAX_INVITE_DAYS ? days : null;
}

/** "Send the invite" can be pressed once there is a name, the email looks like an email and the days are a number from 1 to 30. */
export function canSend(draft: InviteAdminDraft): boolean {
  return (
    draft.name.trim().length > 0 &&
    looksLikeEmail(draft.email) &&
    parseDays(draft.expireDays) !== null
  );
}
