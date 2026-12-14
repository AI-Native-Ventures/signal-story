import { t } from "@signal-story/i18n";
import type { ActivityLogRow } from "../screens/ActivityLog.vm.ts";
import { whenText } from "./format.ts";
import type { ActivityRowData, AdminRowData } from "./types.ts";

// How the activity log words a line. The relay stores who, what and on what as codes; this turns them into the board's words.

/** The actions the log has words for, in the order the "what" filter lists them. */
export const ACTIVITY_ACTIONS = [
  "admin.link_requested",
  "admin.signed_in",
  "admin.signed_out",
  "admin.signed_out_everywhere",
  "admin.invited",
  "admin.invite_accepted",
  "admin.role_changed",
  "admin.removed",
  "admin.profile_changed",
  "computer.linked",
  "computer.renamed",
  "agents.home_set",
  "agents.took_over",
  "agents.gave_back",
  "connection.connected",
  "connection.healthy",
  "connection.needs_attention",
  "setting.changed",
  "entrepreneur.sign_in_unlocked",
  "standin.auto_approved",
  "standin.failing",
  "standin.handed_off",
  "trust.mode_changed",
  "trust.withdrawn",
  "template.fell_back_to_english",
  "agent.instructions_changed",
  "lead.added",
  "pipeline.card_moved",
  "stop_list.added",
  "stop_list.exported",
  "stop_list.removed",
] as const;

export const AGENT_SLUGS = [
  "scout",
  "messenger",
  "designer",
  "support",
  "success",
  "publisher",
  "bookkeeper",
] as const;

const asKey = (action: string) => action.replaceAll(".", "_");

/** What a line says was done. An action the log has no words for is "Made a change", never a raw code. */
export function didText(action: string): string {
  return (ACTIVITY_ACTIONS as readonly string[]).includes(action)
    ? t(`admin.activity-log.did.${asKey(action)}`)
    : t("admin.activity-log.did.other");
}

const capital = (text: string) =>
  text.length === 0 ? text : text[0]?.toUpperCase() + text.slice(1);
/** "stock_photos" gives "Stock photos". Only for a code that is words (lowercase and underscores), never an id. */
const humanize = (code: string) => capital(code.replaceAll("_", " "));
const wordLike = (code: string) => /^[a-z][a-z_]*$/.test(code);

/** The settings this page writes, by their words. Any other setting is "A setting", never its key. */
const SETTING_WORDS: Record<string, string> = {
  "people.stand_in_admin_id":
    "admin.activity-log.on.settings.peopleStandInAdminId",
  "people.stand_in_after_minutes":
    "admin.activity-log.on.settings.peopleStandInAfterMinutes",
  "stand_in.daily_list_send":
    "admin.activity-log.on.settings.standInDailyListSend",
  "stand_in.posts_schedule":
    "admin.activity-log.on.settings.standInPostsSchedule",
};

export type Names = {
  /** The signed-in admin's id, who is "You". */
  meId: string;
  /** Admin names by id (the log is Everything only, and so is the admins list). */
  admins: ReadonlyMap<string, string>;
};

export function namesOf(meId: string, admins: AdminRowData[]): Names {
  return { meId, admins: new Map(admins.map((a) => [a.id, a.name])) };
}

export function whoText(row: ActivityRowData, names: Names): string {
  if (row.actor.kind === "system") return t("admin.activity-log.who.system");
  if (row.actor.kind === "agent") return capital(row.actor.id ?? "");
  if (row.actor.id === names.meId) return t("admin.activity-log.who.you");
  return (
    names.admins.get(row.actor.id ?? "") ?? t("admin.activity-log.on.someone")
  );
}

const ROLE_WORDS: Record<string, string> = {
  everything: "admin.people.role.everything",
  run_the_day: "admin.people.role.runTheDay",
  see_money: "admin.people.role.seeMoney",
};

/**
 * What the line was done to, in words: a person's name (and the roles for a role change), an agent's name, what a
 * computer was called in the line itself, an account's own name, or the words for the kind of thing. A raw id (a uuid,
 * a setting key) is never shown: the relay's lines name things by id, and this turns each kind into its words.
 */
export function onText(row: ActivityRowData, names: Names): string {
  const target = row.target;
  const details =
    row.details !== null && typeof row.details === "object"
      ? (row.details as Record<string, unknown>)
      : {};
  const detailWord = (key: string): string | undefined => {
    const value = details[key];
    return typeof value === "string" && value.trim() !== ""
      ? value.trim()
      : undefined;
  };
  if (target.kind === "admin") {
    const name =
      target.id === names.meId
        ? t("admin.activity-log.who.you")
        : (names.admins.get(target.id ?? "") ??
          t("admin.activity-log.on.someone"));
    const from = ROLE_WORDS[String(details.from)];
    const to = ROLE_WORDS[String(details.to)];
    if (row.action === "admin.role_changed" && from && to)
      return t("admin.activity-log.on.roleChange", {
        name,
        from: t(from),
        to: t(to),
      });
    return name;
  }
  const id = target.id ?? "";
  if (id === "") return "";
  switch (target.kind) {
    case "agent":
      return wordLike(id) ? capital(id) : t("admin.activity-log.on.agent");
    case "connection": {
      try {
        return t(`connections.kinds.${id}.name`);
      } catch {
        return t("admin.activity-log.on.account");
      }
    }
    case "setting": {
      const words = SETTING_WORDS[id];
      return words ? t(words) : t("admin.activity-log.on.setting");
    }
    case "computer":
      // The line itself says what the computer was called; an id alone words as a computer.
      return (
        detailWord("name") ??
        detailWord("to") ??
        t("admin.activity-log.on.computer")
      );
    case "admin_invite":
      return detailWord("name") ?? t("admin.activity-log.on.invite");
    case "business":
      return t("admin.activity-log.on.business");
    case "entrepreneur":
      return wordLike(id)
        ? humanize(id)
        : t("admin.activity-log.on.entrepreneur");
    case "standin":
      return id === "tick" || !wordLike(id)
        ? t("admin.activity-log.on.standin")
        : humanize(id);
    case "approval":
      return t("admin.activity-log.on.approval");
    case "approval_type":
      return wordLike(id) ? humanize(id) : t("admin.activity-log.on.approval");
    default:
      return wordLike(id) ? humanize(id) : t("admin.activity-log.on.something");
  }
}

export function rowOf(
  row: ActivityRowData,
  names: Names,
  now: Date,
): ActivityLogRow {
  return {
    id: String(row.id),
    when: whenText(row.at, now),
    who: whoText(row, names),
    did: didText(row.action),
    on: onText(row, names),
  };
}

/** The "when" filter's choices: days back from now, or all time. */
export const WHEN_CHOICES = ["7", "30", "90", "all"] as const;
export type WhenChoice = (typeof WHEN_CHOICES)[number];

/** The `from` instant of a "when" choice (RFC 3339), or `undefined` for all time. */
export function fromOf(choice: string, now: Date): string | undefined {
  if (choice === "all") return undefined;
  const days = Number(choice);
  if (!Number.isFinite(days)) return undefined;
  return new Date(now.getTime() - days * 86_400_000).toISOString();
}
