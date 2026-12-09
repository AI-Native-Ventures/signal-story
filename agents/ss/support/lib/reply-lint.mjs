// A test-side mirror of the server's reply guard (plan P3-T30, guard::check_reply).
// P3-T30 copies this file's rules (ruling R53: the guard works by topic, not by phrase list).
//
// 1. Normalise first: NFKC, drop format characters (zero-width and the like), reject
//    digits that are not 0-9, map ideographic full stops to a dot.
// 2. A reply that touches money at all (an amount, a percentage, pay, price, cost, fee,
//    charge, month, a cardinal number next to those, any discount or no-charge idea) is
//    allowed only when EVERY money mention is an exact copy of what the server supplied in
//    priceFacts, and the reply has no agreement or negotiation words. Anything else is a
//    hand-off.
// 3. Links, domains, email addresses, handles and phone numbers are blocked.
// The guard fails closed: a false block costs one hand-off, a false pass costs a promise
// the owner can screenshot. The reply lint alone cannot know what the owner asked, so
// P3-T30 must also hand off when the owner's text is a price question (see handoff rules).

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

// ---- money touch
const CONTEXT =
  /%|\bR\b|\brands?\b|\bzar\b|\bpay(?:s|ing|ment|ments)?\b|\bpaid\b|\bprices?\b|\bcosts?\b|\bfees?\b|\bcharg(?:e|es|ed|ing)\b|\bmonth(?:s|ly)?\b|\binstead\b|\binvoices?\b/i;
const NUMBER_WORD =
  "(?:zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)";
const NUMBER_WORD_RE = new RegExp(`\\b${NUMBER_WORD}\\b`, "i");
const BIG_NUMBER_WORD = /\b(?:grand|hundreds?|thousands?|millions?|bucks?)\b/i;
const WINDOW = 25;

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

// ---- discount and no-charge ideas: always a hand-off.
const DISCOUNT = [
  /\bfree(?:bie)?\b/,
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
  /\bcheap(?:er|est)?\b/,
  /\bdeals?\b/,
  /\bspecials?\b/,
  /\bwaiv(?:e|es|ed|er|ers|ing)\b/,
  /\bdiscount(?:s|ed|ing)?\b/,
  /\brefund(?:s|ed|ing|able)?\b/,
  /\bcredit(?:s|ed|ing)?\b(?!\s+cards?\b)/,
  /\boff\b/,
  /\bpercent\b|\bper\s?cent\b/,
  /\bprice\s+drop\b|\bdrop\s+(?:the\s+)?price\b/,
  /\bbetter\s+price\b/,
  /\bpromis(?:e|es|ed|ing)\b/,
  /\bguarant(?:ee|eed|ees|y)\b/,
  /\bcomplimentary\b/,
  /\bfor\s+nothing\b/,
  /\bknock(?:ed|ing)?\b/,
  /\bmoney\s+back\b/,
  /\d\s*\/\s*\d/,
];

// ---- agreement and negotiation words: never next to money.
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

/**
 * Check a reply. Returns { ok, problems }.
 * `priceFacts` is the list the server supplied: [{ label, cents }]. `allowedCents` is a
 * shortcut for tests that only have amounts.
 */
export function lintReply(reply, { priceFacts = [], allowedCents = [] } = {}) {
  const problems = [];
  if (typeof reply !== "string" || reply.trim().length === 0) {
    return { ok: false, problems: ["empty reply"] };
  }
  if ([...reply].length > MAX_REPLY) problems.push(`over ${MAX_REPLY} characters`);

  const text = normalise(reply);
  if (/\p{Nd}/u.test(text.replace(/[0-9]/g, ""))) problems.push("digits that are not 0-9");

  const facts = [...priceFacts, ...allowedCents.map((cents) => ({ label: "", cents }))];
  const allowed = new Set(facts.map((f) => formatRand(f.cents)));

  // Work copy: take out what the server supplied, verbatim. What is left must be free of money.
  let work = text;
  for (const f of facts) {
    if (f.label) work = work.split(`${f.label}: ${formatRand(f.cents)}`).join(" ");
  }
  for (const f of facts) {
    if (f.label) work = work.split(f.label).join(" ");
  }
  let moneyMentions = 0;
  work = work.replace(MONEY, (raw) => {
    moneyMentions += 1;
    const token = raw.replace(/[ ,.]+$/, "");
    if (!allowed.has(token)) problems.push(`amount not in priceFacts: ${token}`);
    return " ";
  });

  let rest = work;
  for (const re of DATE_OR_TIME) rest = rest.replace(re, " ");
  for (const m of rest.matchAll(/\d(?:[\d ,.]*\d)?/g)) {
    const digits = m[0].replace(/\D/g, "").length;
    const near = rest.slice(Math.max(0, m.index - WINDOW), m.index + m[0].length + WINDOW);
    if (digits >= 3) problems.push(`bare number: ${m[0].trim()}`);
    else if (CONTEXT.test(near)) problems.push(`number next to a money word: ${m[0].trim()}`);
  }

  const lower = text.toLowerCase();
  for (const re of DISCOUNT) if (re.test(lower)) problems.push(`discount or no-charge idea: ${re.source}`);
  if (BIG_NUMBER_WORD.test(rest)) problems.push("amount written in words");
  for (const m of rest.matchAll(new RegExp(NUMBER_WORD_RE.source, "gi"))) {
    const near = rest.slice(Math.max(0, m.index - WINDOW), m.index + m[0].length + WINDOW);
    if (CONTEXT.test(near)) problems.push(`number word next to a money word: ${m[0]}`);
  }

  const touchesMoney = moneyMentions > 0 || CONTEXT.test(lower);
  if (touchesMoney && AGREEMENT.test(lower)) problems.push("agreement or negotiation words in a reply about money");

  if (HANDOFF_WORDING.test(text)) problems.push("hand-off wording (the server writes it)");
  if (PHONE.test(text)) problems.push("phone number");
  if (HANDLE.test(text)) problems.push("email address or handle");
  if (hasLink(text)) problems.push("link");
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
