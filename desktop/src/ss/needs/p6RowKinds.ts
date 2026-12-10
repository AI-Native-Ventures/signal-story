import type { AskCheckKey } from "../browser/now/NowScreen.vm.ts";
import type {
  NeedsRowVm,
  NeedsTab,
  NeedsVm,
  NeedsWho,
} from "../screens/Needs.vm.ts";
import { formatAge } from "../screens/keeping.ts";

// The Phase 6 row kinds for the Needs a person screen. Phase 3 owns the screen and the NeedsRowVm shape; Phase 6 raises three
// more kinds of ask (a browser approval or a failed browser check, a trust question, a stand-in handoff). This file turns each
// into a NeedsRowVm and takes those rows into the tab counts and the who filter. Pure data: no markup, no clock (the server
// counts the age), and no copy of its own (the words come in as `P6Words`).

/** A browser approval waiting for a person (P6-T27): a week of posts to schedule, or a review reply to send. */
export type P6BrowserApprovalAsk = {
  kind: "browser_approval";
  /** The id of the owning phase's ask (the row id, and what `approve` is called with). */
  askId: string;
  approvalKind: "schedule_posts" | "answer_review";
  /** "Meta Business Suite". */
  site: string;
  /** The client the page belongs to. */
  client: string;
  ageSeconds: number;
};

/** A run stopped because one of the checks before an ask failed (P6-T27 `browser_check_failed`): no approval card, a row here. */
export type P6BrowserCheckFailedAsk = {
  kind: "browser_check_failed";
  askId: string;
  site: string;
  client: string;
  failedCheck: AskCheckKey;
  ageSeconds: number;
};

/** A question from the trust ledger (P6-T21): this approval type has earned trust, do you want to give it? */
export type P6TrustAsk = {
  kind: "trust_ready";
  askId: string;
  /** The `ss_approval_types` key ("preview_send"). */
  approvalType: string;
  /** The type's label from `ss_approval_types`. */
  typeLabel: string;
  /** The 30 day fold (`TypeRecord`). */
  record: {
    approvals: number;
    changed: number;
    undone: number;
    complaints: number;
  };
  ageSeconds: number;
};

/**
 * An approval that waited past the handoff age and went to the named stand-in (P6-T24 `ss_approval_stand_in`). Money never
 * goes to a stand-in, so there is no money handoff to draw. `client` is absent for an approval that belongs to no one client
 * (the daily list).
 */
export type P6StandInAsk = {
  kind: "stand_in_handoff";
  askId: string;
  approvalId: string;
  /** What is waiting, from the approval type's label ("Daily list"). */
  approvalLabel: string;
  client: string | null;
  standIn: { id: string; name: string };
  ageSeconds: number;
};

export type P6Ask =
  | P6BrowserApprovalAsk
  | P6BrowserCheckFailedAsk
  | P6TrustAsk
  | P6StandInAsk;
export type P6RowKind = P6Ask["kind"];

/** The words a row needs. The caller builds these from the catalogue; see P6_LABEL_KEYS for the ones that already exist. */
export type P6Words = {
  /** The owner of a row nobody in particular holds ("Signal Story"). */
  signalStory: string;
  kindLabel: {
    browser_approval: Record<P6BrowserApprovalAsk["approvalKind"], string>;
    browser_check_failed: string;
    trust_ready: string;
    stand_in_handoff: string;
  };
  checkName: Record<AskCheckKey, string>;
  /** The line under a trust question, from how many approvals it has earned it on. */
  trustSummary: (approvals: number) => string;
};

/**
 * Catalogue keys that already exist for these words, and `null` where the catalogue has nothing yet (those strings are
 * needed before the wiring task can bind this file; see the P6-T06 report).
 */
export const P6_LABEL_KEYS = {
  signalStory: "needs.who.signalStory",
  browserApproval: [
    "p6.browserApprovals.groups.schedule_posts",
    "p6.browserApprovals.groups.answer_review",
  ],
  browserCheckFailed: null,
  trustReady: "p6.agentsTrust.ready",
  standInHandoff: null,
  checkName: [
    "p6.browserNow.checks.page",
    "p6.browserNow.checks.words_and_picture",
    "p6.browserNow.checks.not_there_already",
  ],
  trustSummary: null,
} as const;

/** Everything Phase 6 raises is Signal Story's to answer, so it is held by Signal Story or by its named stand-in (a person there). */
export function mapP6Ask(ask: P6Ask, words: P6Words): NeedsRowVm {
  const signalStory = { name: words.signalStory, entrepreneur: false };
  switch (ask.kind) {
    case "browser_approval":
      return {
        id: ask.askId,
        kind: ask.kind,
        kindLabel: words.kindLabel.browser_approval[ask.approvalKind],
        tone: "info",
        age: formatAge(ask.ageSeconds),
        name: ask.client,
        summary: ask.site,
        owner: signalStory,
      };
    case "browser_check_failed":
      return {
        id: ask.askId,
        kind: ask.kind,
        kindLabel: words.kindLabel.browser_check_failed,
        tone: "attention",
        age: formatAge(ask.ageSeconds),
        name: ask.client,
        summary: `${ask.site}, ${words.checkName[ask.failedCheck]}`,
        owner: signalStory,
      };
    case "trust_ready":
      return {
        id: ask.askId,
        kind: ask.kind,
        kindLabel: words.kindLabel.trust_ready,
        tone: "info",
        age: formatAge(ask.ageSeconds),
        name: ask.typeLabel,
        summary: words.trustSummary(ask.record.approvals),
        owner: signalStory,
      };
    case "stand_in_handoff":
      return {
        id: ask.askId,
        kind: ask.kind,
        kindLabel: words.kindLabel.stand_in_handoff,
        tone: "info",
        age: formatAge(ask.ageSeconds),
        name: ask.client ?? ask.approvalLabel,
        summary: ask.approvalLabel,
        owner: { name: ask.standIn.name, entrepreneur: false },
      };
    default:
      throw new Error(`unknown Phase 6 ask kind: ${(ask as P6Ask).kind}`);
  }
}

/** The data behind the who filter: how many of these rows each filter holds. */
export function p6WhoCounts(
  rows: readonly NeedsRowVm[],
): Record<NeedsWho, number> {
  const entrepreneurs = rows.filter((row) => row.owner.entrepreneur).length;
  return {
    everyone: rows.length,
    signal_story: rows.length - entrepreneurs,
    entrepreneurs,
  };
}

/** The board has no tab for these kinds, so they show under All and nowhere else. */
const P6_TABS: readonly NeedsTab[] = ["all"];

/**
 * The server's view model with Phase 6 rows added: counts on All, on the who filters and on the rail link, and the rows
 * themselves when All is the tab and the filter holds them.
 */
export function withP6Rows(
  vm: NeedsVm,
  p6Rows: readonly NeedsRowVm[],
): NeedsVm {
  const who = p6WhoCounts(p6Rows);
  const shown =
    P6_TABS.includes(vm.tab) && who[vm.who] > 0
      ? p6Rows.filter(
          (row) =>
            vm.who === "everyone" ||
            row.owner.entrepreneur === (vm.who === "entrepreneurs"),
        )
      : [];
  return {
    ...vm,
    needsAPerson: vm.needsAPerson + p6Rows.length,
    tabs: vm.tabs.map((item) =>
      P6_TABS.includes(item.tab)
        ? { ...item, count: item.count + p6Rows.length }
        : item,
    ),
    filters: vm.filters.map((item) => ({
      ...item,
      count: item.count + who[item.who],
    })),
    rows: [...vm.rows, ...shown],
  };
}
