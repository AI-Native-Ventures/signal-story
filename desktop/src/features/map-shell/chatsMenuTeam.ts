/**
 * Who is in "Your team" in the Chats menu.
 *
 * The menu used to list the chats a person already had. A teammate they had never written to
 * (a new Head of Sales, Finance, Operations) was simply missing, so the team looked
 * incomplete. The team is now the company's team: Scout, the lead of each part of the company
 * in the order the map shows them, the other employees this app runs, then the people. A
 * teammate with no chat yet still has a row; opening it starts the chat.
 */

/** A direct chat, as much of it as this module reads. */
export type TeamChat = Readonly<{
  id: string;
  /**
   * The one other person in a two-person chat, as the menu already works it out for the
   * row's picture and name. `null` for a group or a note to self.
   */
  partnerPubkey: string | null;
}>;

/** A member of the company team, as much of it as this module reads. */
export type TeamRosterMember = Readonly<{
  pubkey: string;
  kind: "human" | "employee";
  fallbackName: string | null;
  /** Relay role of a person; `null` for someone who is not a member of the company. */
  role: string | null;
  /** Set when this app runs the employee. */
  managedAgent: unknown | null;
  /** What the relay knows of the employee, when it runs somewhere else. */
  relayAgent: Readonly<{ status?: string | null }> | null;
  position: Readonly<{ head: Readonly<{ status: string }> }> | null;
}>;

export type TeamSlot = Readonly<{
  state: string;
  leadPubkey: string | null;
}>;

export type ChatsTeamRow = Readonly<
  | {
      kind: "chat";
      /** The existing direct chat. */
      channelId: string;
      label: string;
      /** The teammate this chat is with, when it is a team chat. */
      member: { pubkey: string; isAgent: boolean } | null;
    }
  | {
      kind: "member";
      /** A teammate with no chat yet. Opening the row starts one. */
      pubkey: string;
      label: string;
      isAgent: boolean;
    }
>;

const lower = (value: string) => value.toLowerCase();

/**
 * The rows of the menu in two groups: the team, and every other chat the person still has.
 *
 * A chat with someone who is no longer on the team (a removed person, a stopped employee, an
 * older copy of one) is not the team. It used to be listed under "Your team" and made the
 * team look as if nobody had been removed. Such a chat is a chat the person can remove.
 */
export function splitChatsTeamRows(rows: readonly ChatsTeamRow[]): {
  team: ChatsTeamRow[];
  others: Extract<ChatsTeamRow, { kind: "chat" }>[];
} {
  const team: ChatsTeamRow[] = [];
  const others: Extract<ChatsTeamRow, { kind: "chat" }>[] = [];
  for (const row of rows) {
    if (row.kind === "chat" && row.member === null) others.push(row);
    else team.push(row);
  }
  return { team, others };
}

function memberName(
  member: TeamRosterMember,
  names: Readonly<Record<string, string | null | undefined>>,
): string | null {
  return (
    names[lower(member.pubkey)]?.trim() || member.fallbackName?.trim() || null
  );
}

export function buildChatsTeamRows(input: {
  /** Direct chats in the order the menu already shows them. */
  chats: readonly TeamChat[];
  chatLabels: Readonly<Record<string, string | undefined>>;
  members: readonly TeamRosterMember[];
  /** The parts of the company in map order, each with its lead when it has one. */
  slots: readonly TeamSlot[];
  /** Profile names by lowercase pubkey. */
  names: Readonly<Record<string, string | null | undefined>>;
  currentPubkey?: string | null;
}): ChatsTeamRow[] {
  const me = input.currentPubkey ? lower(input.currentPubkey) : null;
  const chatByPartner = new Map<string, TeamChat>();
  for (const chat of input.chats) {
    const partner = chat.partnerPubkey ? lower(chat.partnerPubkey) : null;
    if (partner && partner !== me && !chatByPartner.has(partner)) {
      chatByPartner.set(partner, chat);
    }
  }
  const active = input.members.filter((member) => {
    const status = member.position?.head.status;
    return (
      lower(member.pubkey) !== me &&
      status !== "terminated" &&
      status !== "paused"
    );
  });
  const byPubkey = new Map(
    active.map((member) => [lower(member.pubkey), member]),
  );
  const leads = input.slots
    .filter((slot) => slot.state === "filled" && slot.leadPubkey)
    .map((slot) => lower(slot.leadPubkey as string))
    .filter((pubkey) => byPubkey.has(pubkey));
  const leadSet = new Set(leads);

  // An employee belongs in the menu when the company map names it, this app runs it, it is
  // running somewhere else right now, or the person already chats with it. Agents the relay
  // still remembers from an older install are none of these, and would show up as a second
  // "Scout".
  const current = (member: TeamRosterMember) =>
    leadSet.has(lower(member.pubkey)) ||
    member.managedAgent !== null ||
    member.relayAgent?.status === "online" ||
    member.relayAgent?.status === "away" ||
    chatByPartner.has(lower(member.pubkey));
  const named = (member: TeamRosterMember) => memberName(member, input.names);
  const byName = (left: TeamRosterMember, right: TeamRosterMember) =>
    (named(left) ?? "").localeCompare(named(right) ?? "") ||
    left.pubkey.localeCompare(right.pubkey);
  const isScout = (member: TeamRosterMember) =>
    named(member)?.toLowerCase() === "scout";

  const employees = active.filter(
    (member) => member.kind === "employee" && current(member),
  );
  const people = active
    .filter((member) => member.kind === "human" && member.role !== null)
    .sort(byName);
  const ordered = [
    ...employees.filter(isScout).sort(byName),
    ...leads.map((pubkey) => byPubkey.get(pubkey) as TeamRosterMember),
    ...employees
      .filter(
        (member) => !isScout(member) && !leadSet.has(lower(member.pubkey)),
      )
      .sort(byName),
    ...people,
  ];

  // Two employees can carry one name (an older copy beside the current one). One row per name:
  // the one the company map names, else the one already chatted with, else the first.
  const rank = (member: TeamRosterMember) => {
    const pubkey = lower(member.pubkey);
    if (leadSet.has(pubkey)) return 0;
    return chatByPartner.has(pubkey) ? 1 : 2;
  };
  const team: TeamRosterMember[] = [];
  const seenPubkeys = new Set<string>();
  const seenEmployeeNames = new Map<string, number>();
  for (const member of ordered) {
    const pubkey = lower(member.pubkey);
    if (seenPubkeys.has(pubkey)) continue;
    const name = named(member);
    if (!name) continue;
    if (member.kind === "employee") {
      const key = name.toLowerCase();
      const at = seenEmployeeNames.get(key);
      if (at !== undefined) {
        if (rank(member) < rank(team[at])) {
          seenPubkeys.delete(lower(team[at].pubkey));
          team[at] = member;
          seenPubkeys.add(pubkey);
        }
        continue;
      }
      seenEmployeeNames.set(key, team.length);
    }
    seenPubkeys.add(pubkey);
    team.push(member);
  }

  const usedChats = new Set<string>();
  const rows: ChatsTeamRow[] = team.map((member) => {
    const pubkey = lower(member.pubkey);
    const label = named(member) as string;
    const isAgent = member.kind === "employee";
    const chat = chatByPartner.get(pubkey);
    if (!chat) return { kind: "member", pubkey, label, isAgent };
    usedChats.add(chat.id);
    return {
      kind: "chat",
      channelId: chat.id,
      label,
      member: { pubkey, isAgent },
    };
  });
  // Every other chat the person has (a note to self, a group, someone outside the team) stays.
  // One that carries a teammate's name is a chat with an older copy of that employee: it keeps
  // its history, and says what it is instead of looking like a second teammate.
  const teamLabels = new Set(rows.map((row) => row.label.toLowerCase()));
  for (const chat of input.chats) {
    if (usedChats.has(chat.id)) continue;
    const label = input.chatLabels[chat.id] ?? "Chat";
    rows.push({
      kind: "chat",
      channelId: chat.id,
      label: teamLabels.has(label.toLowerCase())
        ? `${label} (earlier chat)`
        : label,
      member: null,
    });
  }
  return rows;
}
