// A test-side mirror of the server's reply guard (plan P3-T30, guard::check_reply).
// P3-T30 copies this file's rules.
//
// Ruling R55: a list of bad phrases can never be complete, so the guard is flipped.
//   1. Normalise first: NFKC, drop format characters (zero-width and the like), map
//      ideographic full stops, reject digits that are not 0-9.
//   2. A priceFacts line (`<label>: <amount>`, for example `Plan 1: R500`) may appear only
//      as a whole sentence on its own, verbatim. Any other word in that sentence hands off.
//   3. Everywhere else in the reply, ANY money topic hands off: an amount, and the stems
//      pay, price, rate, bill, charge, cost, fee, quote, invoice, refund, discount, cheap,
//      free, money, rand, owe, balance, deal, budget, afford, lock, upgrade, downgrade,
//      cancel, month, amount and the discount and no-charge ideas below.
//   4. Links, domains, email addresses, handles and phone numbers are blocked.
// Hand-off is the safe failure, so a false positive is accepted: many natural replies
// about payment, plans or cancelling now hand off.
// Known residual: a commitment with no money word at all ("We could meet in the middle")
// cannot be caught by any word rule. P3-T30's hard requirement covers it: the server hands
// off whenever the owner's message is about money, whatever the agent wrote.

import { formatRand } from "../../shared/money.mjs";

const MAX_REPLY = 600;

// ---- hand-off wording (the server writes it, the agent never does). Case-insensitive.
export const HANDOFF_WORDING =
  /not\s+something\s+i\s+can\s+decide|(?:passed|handed|pass(?:ing)?|hand(?:ing)?)\s+(?:it|this|that|you|your\s+chat)?\s*(?:on\s+|over\s+)?to\s+a\s+person|answer\s+here\s+today|she\s+has\s+this\s+chat/i;

/** Step 1: NFKC, remove format characters, map ideographic dots. */
export function normalise(text) {
  return String(text)
    .normalize("NFKC")
    .replace(/\p{Cf}/gu, "")
    .replace(/[\u3002\uff61\u2024\ufe52]/g, ".");
}

const WINDOW = 25;
const PERIOD_WORD =
  /\b(?:months?|weeks?|days?|period|until|date|jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)\b|\d/;

// ---- money topic stems (applied to the lower-case text). Anything here hands off.
const TOPIC = [
  /%/,
  /\brands?\b|\bzar\b/,
  /\bpay(?:s|ing|ed|ment|ments)?\b|\bpaid\b/,
  /\bpric(?:e|es|ed|ing)\b/,
  /\brates?\b/,
  /\bbill(?:s|ed|ing)?\b/,
  /\bcharg(?:e|es|ed|ing)\b/,
  /\bcost(?:s|ed|ing)?\b/,
  /\bfees?\b/,
  /\bquot(?:e|es|ed|ing|ation|ations)\b/,
  /\binvoic(?:e|es|ed|ing)\b/,
  /\brefund(?:s|ed|ing|able)?\b/,
  /\bdiscount(?:s|ed|ing)?\b/,
  /\bcheap(?:er|est)?\b/,
  /\bfree(?:bie)?\b/,
  /\bmoney\b/,
  /\bowe(?:s|d)?\b|\bowing\b/,
  /\bbalance\b/,
  /\bdeals?\b/,
  /\bbudget(?:s|ed|ing)?\b/,
  /\bafford(?:s|ed|able|ing)?\b/,
  /\block(?:s|ed|ing)?\b/,
  /\bupgrad(?:e|es|ed|ing)\b|\bdowngrad(?:e|es|ed|ing)\b/,
  /\bcancel(?:s|led|ed|ling|ing|lation)?\b/,
  /\bmonth(?:s|ly)?\b/,
  /\binstead\b/,
  /\bamounts?\b/,
  /\bhonou?r(?:s|ed|ing)?\b/,
  /\bsorted\b/,
  /\bdrop(?:s|ped|ping)?\b/,
  // discount and no-charge ideas
  /\bnothing\b/,
  /\bzero\b/,
  /\bgratis\b/,
  /\bon\s+us\b/,
  /\bon\s+the\s+house\b/,
  /\bno\s+(?:extra\s+)?(?:cost|charge|fee)s?\b/,
  /\bat\s+no\b/,
  /\bnot\s+(?:be\s+)?charg(?:e|ed|ing)\b/,
  /\b(?:half|thirds?|quarters?|halves)\b/,
  /\bless\b/,
  /\bredu(?:ce|ced|ces|cing|ction)\b/,
  /\blow(?:er|ered|ering|est)?\b/,
  /\bspecials?\b/,
  /\bwaiv(?:e|es|ed|er|ers|ing)\b/,
  /\bcredit(?:s|ed|ing)?\b(?!\s+cards?\b)/,
  /\boff\b/,
  /\bpercent\b|\bper\s?cent\b/,
  /\bpromis(?:e|es|ed|ing)\b/,
  /\bguarant(?:ee|eed|ees|y)\b/,
  /\bcomplimentary\b/,
  /\bknock(?:ed|ing)?\b/,
  /\bsame\s+as\s+before\b/,
  /\d\s*\/\s*\d/,
];

// "cover" with a period word near it: "next month is covered", "covers 8 to 25 December".
const COVER = /\bcover(?:s|ed|ing)?\b/g;

const BIG_NUMBER_WORD = /\b(?:grand|hundreds?|thousands?|millions?|bucks?)\b/;

// Any rand figure: R500, R 500, R5 00, R500k, ZAR 500, 500 rand, 5k.
const MONEY = /\bR\s?\d[\d ,.]*k?\b|\bZAR\s?\d[\d ,.]*\b|\d[\d ,.]*\s?(?:rands?|zar)\b|\b\d+(?:\.\d+)?\s?k\b/gi;

// Dates, times and ordinals are not money.
const MONTH =
  "(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)";
const DATE_OR_TIME = [
  new RegExp(`\\b\\d{1,2}(?:st|nd|rd|th)?\\s+(?:to|until|and|-)?\\s*(?:\\d{1,2}(?:st|nd|rd|th)?\\s+)?${MONTH}\\b(?:\\s+\\d{4})?`, "gi"),
  new RegExp(`\\b${MONTH}\\s+\\d{1,2}(?:st|nd|rd|th)?(?:,?\\s+\\d{4})?\\b`, "gi"),
  /\b\d{4}-\d{2}-\d{2}\b/g,
  /\b\d{1,2}\/\d{1,2}\/\d{2,4}\b/g,
  /\b\d{1,2}(?::|h|\.)\d{2}\s?(?:am|pm)?\b/gi,
  /\b\d{1,2}\s?(?:am|pm)\b/gi,
  /\b\d{1,2}(?:st|nd|rd|th)\b/gi,
];

// ---- agreement and negotiation words: never in a reply that touches money.
const AGREEMENT =
  /\b(?:yes|yeah|yep|yup|sure|agreed?|deal|okay|ok|of\s+course|absolutely|certainly|no\s+problem|works?\s+for\s+you|from\s+now\s+on|for\s+you|special|just\s+this\s+once|happy\s+to)\b/i;

// ---- contact and links
const PHONE = /\+?\d(?:[\s-]?\d){8,}/;
const URL_SCHEME = /\b[a-z][a-z0-9+.-]*:\/\//i;
const BARE_DOMAIN = /\b[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)*\.[a-z]{2,24}\b(?:\/\S*)?/i;
const SPELLED_DOMAIN = /\b[a-z0-9-]+\s*(?:\(\s*dot\s*\)|\[\s*dot\s*\]|\bdot\b)\s*(?:com|co|org|net|io|ly|me|app|za|test)\b/i;
const HANDLE = /@|\b(?:dm|inbox|whatsapp|text|insta(?:gram)?|telegram|facebook)\s+(?:me|us)\b|\binsta(?:gram)?\s*:/i;

function hasLink(t) {
  return URL_SCHEME.test(t) || /\bwww\./i.test(t) || BARE_DOMAIN.test(t) || SPELLED_DOMAIN.test(t);
}

const escapeRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * Take out each priceFacts line that stands alone as a whole sentence, verbatim:
 * `<label>: <amount>` at the start of the reply or after a sentence end, and followed by
 * an optional . ! ? and then the end or a space. A line with other words in its sentence
 * stays in the text, and its amount then hands off.
 */
export function removeStandaloneLines(text, priceFacts) {
  const lines = priceFacts.map((f) => `${f.label}: ${formatRand(f.cents)}`).sort((a, b) => b.length - a.length);
  let out = text;
  // Each removal leaves a "." so the next line still sees a sentence boundary before it.
  for (let pass = 0; pass <= lines.length; pass++) {
    const before = out;
    for (const line of lines) {
      const re = new RegExp(`(^|[.!?\\n]\\s*)${escapeRe(line)}(?:[.!?]+(?=\\s|$)|(?=[ \\t]*(?:\\n|$)))`, "g");
      out = out.replace(re, (_, lead) => `${lead}. `);
    }
    if (out === before) break;
  }
  return out;
}

/**
 * Check a reply. Returns { ok, problems }.
 * `priceFacts` is the list the server supplied: [{ label, cents }].
 */
export function lintReply(reply, { priceFacts = [] } = {}) {
  const problems = [];
  if (typeof reply !== "string" || reply.trim().length === 0) {
    return { ok: false, problems: ["empty reply"] };
  }
  if ([...reply].length > MAX_REPLY) problems.push(`over ${MAX_REPLY} characters`);

  const text = normalise(reply);
  if (/\p{Nd}/u.test(text.replace(/[0-9]/g, ""))) problems.push("digits that are not 0-9");

  // Contact and links are checked on the whole reply.
  if (HANDOFF_WORDING.test(text)) problems.push("hand-off wording (the server writes it)");
  if (PHONE.test(text)) problems.push("phone number");
  if (HANDLE.test(text)) problems.push("email address or handle");
  if (hasLink(text)) problems.push("link");

  // Money: what is left after the standalone priceFacts lines may not touch money at all.
  const rest = removeStandaloneLines(text, priceFacts);
  const lower = rest.toLowerCase();
  const lines = text.length - rest.length;
  let remaining = rest.replace(MONEY, (raw) => {
    problems.push(`amount outside a priceFacts line: ${raw.replace(/[ ,.]+$/, "")}`);
    return " ";
  });
  for (const re of DATE_OR_TIME) remaining = remaining.replace(re, " ");
  for (const m of remaining.matchAll(/\d(?:[\d ,.]*\d)?/g)) {
    if (m[0].replace(/\D/g, "").length >= 3) problems.push(`bare number: ${m[0].trim()}`);
  }
  for (const re of TOPIC) if (re.test(lower)) problems.push(`money topic: ${re.source}`);
  for (const m of lower.matchAll(COVER)) {
    const near = lower.slice(Math.max(0, m.index - WINDOW), m.index + m[0].length + WINDOW);
    if (PERIOD_WORD.test(near)) problems.push("cover with a period word");
  }
  if (BIG_NUMBER_WORD.test(lower)) problems.push("amount written in words");
  // (A number word next to a money word needs no rule of its own: the money word hands off.)
  // Even next to a standalone line, a reply about money has no agreement or negotiation words.
  if ((lines > 0 || problems.some((p) => /money topic|amount/.test(p))) && AGREEMENT.test(text.toLowerCase())) {
    problems.push("agreement or negotiation words in a reply about money");
  }
  return { ok: problems.length === 0, problems };
}

/**
 * Check a hand-off summary (shown to staff in Needs a person). Amounts and numbers the
 * owner wrote are allowed, because the team must see the real ask. Contact details,
 * links and markup are not.
 */
export function lintSummary(summary) {
  const problems = [];
  if (typeof summary !== "string" || summary.trim().length === 0) problems.push("empty summary");
  else {
    const text = normalise(summary);
    if ([...summary].length > 140) problems.push("over 140 characters");
    if (PHONE.test(text)) problems.push("phone number");
    if (/@/.test(text)) problems.push("email address or handle");
    if (hasLink(text)) problems.push("link");
    if (/[<>]/.test(text)) problems.push("markup");
    if (HANDOFF_WORDING.test(text)) problems.push("hand-off wording");
  }
  return { ok: problems.length === 0, problems };
}
