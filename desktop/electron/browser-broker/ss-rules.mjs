import { classifyAction as colonyClassify } from "./classifier.mjs";

/**
 * Signal Story browser rules on the Mac (P6-T30). The server is the authority
 * (crates/ss-p6-rules, golden table ui-refs/fixtures/admin/browser-rules.golden.json);
 * this is the broker's first filter and it fails closed: a name nobody listed
 * asks, a trust flag that is not exactly true is no trust, and an error while
 * classifying an element hands the tab over.
 *
 * Colony's element classifier (classifier.mjs) and per-origin send rules
 * (send-rules.mjs) are wrapped, not rewritten.
 */

/** @typedef {"go"|"go_up_to_cap"|"ask_until_trusted"|"ask_always"|"hand_over"} Decision */

const SCOPE_ANYTHING = "anything";
const SCOPE_SCHEDULING_ONLY = "scheduling_only";

/**
 * The golden table, in board order. ss-rules.test.mjs reads the golden file
 * and fails if a key, alias or phrase is missing here or decided differently.
 * Names are lower case; lookups lower-case the input.
 */
const TABLE = Object.freeze([
  row(
    "read_page",
    "go",
    ["read_page", "read_listing"],
    ["a lead's facebook page", "a google listing"],
  ),
  row(
    "fill_without_send",
    "go",
    ["fill_without_send", "write_post_draft", "type_reply_draft"],
    ["write a post", "type a reply"],
  ),
  row(
    "send_post_schedule",
    "ask_until_trusted",
    ["send_post_schedule", "schedule_post", "answer_review"],
    ["schedule a week of posts", "answer a review"],
    ["send_post_schedule", "schedule_post", "schedule a week of posts"],
  ),
  row(
    "change_settings",
    "ask_always",
    ["change_settings", "change_opening_hours", "change_page_details"],
    ["opening hours on google", "page details"],
  ),
  row(
    "delete",
    "ask_always",
    ["delete", "remove_post", "remove_scheduled_post"],
    ["remove a post", "remove a scheduled post"],
  ),
  row(
    "buy_address",
    "go_up_to_cap",
    ["buy_address", "buy_domain"],
    [
      "buy an address from the prepaid balance",
      "buy an address for up to r200",
    ],
  ),
  row(
    "pay_other",
    "hand_over",
    ["pay_other", "enter_card", "new_subscription"],
    ["a card form", "a new subscription"],
  ),
  row(
    "credential_or_code",
    "hand_over",
    ["credential_or_code", "sign_in", "enter_code", "robot_check"],
    ["sign in", "a code sent to your phone", "a robot check"],
  ),
]);

function row(key, decision, actionKeys, examples, scheduling = []) {
  return Object.freeze({
    key,
    decision,
    names: Object.freeze([key, ...actionKeys, ...examples]),
    scheduling: new Set(scheduling),
  });
}

/** name -> row. A Map, so "__proto__" and "constructor" are plain misses. */
const BY_NAME = new Map();
for (const r of TABLE) for (const n of r.names) BY_NAME.set(n, r);

/** Every name the table knows (keys, action keys, phrases, scheduling names). */
export function knownActions() {
  const out = new Set();
  for (const r of TABLE) {
    for (const n of r.names) out.add(n);
    for (const n of r.scheduling) out.add(n);
  }
  return [...out];
}

/** Trust is real only when the flag is exactly `true`. */
function isTrusted(ctx) {
  return ctx !== null && typeof ctx === "object" && ctx.siteTrusted === true;
}

/** Only the exact wide scope widens trust. Anything else is the narrow one. */
function isWide(ctx) {
  return (
    ctx !== null && typeof ctx === "object" && ctx.scope === SCOPE_ANYTHING
  );
}

/** The "ask until trusted" row, read with the site's trust. */
function untilTrusted(ctx, isScheduling) {
  if (isTrusted(ctx) && (isWide(ctx) || isScheduling)) return "go";
  return "ask_until_trusted";
}

/**
 * The decision for one action, by its action key or a board phrase (case and
 * outer spaces do not matter). Anything not in the golden table is
 * "ask_always", on a trusted site too.
 *
 * @param {unknown} action
 * @param {{siteTrusted?: boolean, scope?: string}} [ctx]
 * @returns {Decision}
 */
export function classifyAction(action, ctx = {}) {
  if (typeof action !== "string") return "ask_always";
  const found = BY_NAME.get(action.trim().toLowerCase());
  if (!found) return "ask_always";
  if (found.decision === "ask_until_trusted")
    return untilTrusted(ctx, found.scheduling.has(action.trim().toLowerCase()));
  return found.decision;
}

/**
 * Buying a website address: goes ahead only within the per-address cap
 * (inclusive) and the prepaid balance. Integer cents only; anything else asks.
 *
 * @returns {"go"|"ask"}
 */
export function buyAddress(priceCents, capCents, balanceCents) {
  for (const n of [priceCents, capCents, balanceCents])
    if (!Number.isSafeInteger(n)) return "ask";
  if (priceCents <= 0 || capCents < 0 || balanceCents < 0) return "ask";
  return priceCents <= capCents && priceCents <= balanceCents ? "go" : "ask";
}

const SEVERITY = Object.freeze({
  go: 0,
  go_up_to_cap: 1,
  ask_until_trusted: 2,
  ask_always: 3,
  hand_over: 4,
});

/**
 * What each Colony reason code means in Signal Story terms. A code nobody
 * listed is "ask_always". "ask_until_trusted" here means a send or post that
 * is not known to be scheduling, so only the wide scope lifts it.
 */
const REASON_DECISION = new Map([
  ["payment", "hand_over"],
  ["payment_link_create", "hand_over"],
  ["transfer", "hand_over"],
  ["credential_field", "hand_over"],
  ["secret_in_text", "hand_over"],
  ["credential_form", "hand_over"],
  ["credential_form_submit", "hand_over"],
  ["destructive", "ask_always"],
  ["permission", "ask_always"],
  ["dialog_confirm", "ask_always"],
  ["enter_submit", "ask_always"],
  ["enter_submit_no_form", "ask_always"],
  ["cross_origin_form", "ask_always"],
  ["file_download", "ask_always"],
  ["file_upload", "ask_always"],
  ["external_protocol_link", "ask_always"],
  ["use_upload_tool", "ask_always"],
  ["send_or_post", "ask_until_trusted"],
]);

/**
 * Classify one element action (click, type, upload and so on) with Colony's
 * classifier, then read the answer through the golden decisions. The strictest
 * reason wins. Colony's own answer is returned beside the decision: a Colony
 * "deny" is still a refusal whatever the decision says. Any error hands over.
 *
 * @returns {{decision: Decision, colony: object|null}}
 */
export function classifyElement(input, ctx = {}) {
  try {
    if (input === null || typeof input !== "object")
      return { decision: "hand_over", colony: null };
    const colony = colonyClassify(input);
    if (colony.decision === "allow") return { decision: "go", colony };
    let worst = "go";
    // A Colony confirm or deny with no reasons is still not "go".
    if (colony.reasons.length === 0) worst = "ask_always";
    for (const reason of colony.reasons) {
      let d = REASON_DECISION.get(reason.code) ?? "ask_always";
      if (d === "ask_until_trusted") d = untilTrusted(ctx, false);
      if (SEVERITY[d] > SEVERITY[worst]) worst = d;
    }
    return { decision: worst, colony };
  } catch {
    return { decision: "hand_over", colony: null };
  }
}

/**
 * Site trust for one business and origin, from Colony's send-rule store. This
 * is a local hint: the server decides. Any error, or a store that is missing,
 * is "not trusted".
 *
 * @param {{store?: {has: Function}, businessId?: string, origin?: string, scope?: string}} args
 * @returns {Promise<{siteTrusted: boolean, scope: string}>}
 */
export async function ctxForSite({ store, businessId, origin, scope } = {}) {
  const wide = scope === SCOPE_ANYTHING;
  const scopeName = wide ? SCOPE_ANYTHING : SCOPE_SCHEDULING_ONLY;
  try {
    const trusted = (await store.has(businessId, origin)) === true;
    return { siteTrusted: trusted, scope: scopeName };
  } catch {
    return { siteTrusted: false, scope: scopeName };
  }
}
