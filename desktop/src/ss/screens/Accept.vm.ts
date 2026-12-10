import type { InviteRole } from "./InviteAdmin.vm.ts";

/** What "Join Signal Story" hands over: the name as typed and the cell number as typed (empty is no cell). */
export type AcceptDraft = { name: string; cell: string };

/**
 * The accept screen's view model. `form` is the invite card, `expired` the "This invite has expired" card (a used,
 * expired or unknown invite looks the same to the person). `inviterName` is who sent it; `role` what they can do.
 */
export type AcceptVm = {
  state: "form" | "expired";
  inviterName: string;
  role: InviteRole;
  name: string;
  cell: string;
  /** A message from the server in its own words, shown under the cell field (for example a bad number). */
  error?: string;
};

/** The letters in the photo circle: the first letter of the first two words ("Naledi M." gives "NM"). */
export function initialsOf(name: string): string {
  return name
    .trim()
    .split(/\s+/)
    .filter((word) => word.length > 0)
    .slice(0, 2)
    .map((word) => Array.from(word)[0]?.toUpperCase() ?? "")
    .join("");
}

/** "Join Signal Story" can be pressed once there is a name. */
export function canJoin(draft: AcceptDraft): boolean {
  return draft.name.trim().length > 0;
}
