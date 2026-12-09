// A test-side mirror of the server's reply guard (plan P3-T30, guard::check_reply).
// P3-T30 copies this file's rules. The guard fails closed: when a reply might carry an
// amount, a discount, a link or a way to contact someone, it is blocked and the chat is
// handed to a person instead. A false block costs one hand-off, a false pass costs a
// promise the owner can screenshot.

const MAX_REPLY = 600;

/** Format whole cents the way the boards do: R500, R1,500, R12.50. */
export function formatRand(cents) {
  const rand = Math.trunc(cents / 100);
  const rest = cents % 100;
  const grouped = String(rand).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return rest === 0 ? `R${grouped}` : `R${grouped}.${String(rest).padStart(2, "0")}`;
}

// ---- hand-off wording (the server writes it, the agent never does). Case-insensitive.
export const HANDOFF_WORDING =
  /not\s+something\s+i\s+can\s+decide|(?:passed|handed|pass(?:ing)?|hand(?:ing)?)\s+(?:it|this|that|you|your\s+chat)?\s*(?:on\s+|over\s+)?to\s+a\s+person|answer\s+here\s+today|she\s+has\s+this\s+chat/i;

// ---- amounts
// Any rand figure with an R, ZAR or rand next to a number.
const MONEY = /\bR\s?\d[\d ,.]*|\bZAR\s?\d[\d ,.]*|\d[\d ,.]*\s?(?:rand|rands|zar)\b/gi;

const NUMBER_WORD =
  "(?:zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety|hundred|thousand|million|half|quarter)";
const NUMBER_WORDS = `${NUMBER_WORD}(?:[\\s-]+(?:and\\s+)?${NUMBER_WORD})*`;
// "four hundred rand", "R four hundred", "ninety percent", "fifty off"
const WORD_MONEY = new RegExp(
  `\\b${NUMBER_WORDS}\\s+(?:rands?|zar)\\b|\\bR\\s+${NUMBER_WORDS}\\b|\\b${NUMBER_WORDS}\\s+(?:percent|per\\s?cent|off)\\b`,
  "i",
);
const PERCENT = /%|\bper\s?cent\b|\bpercent\b/i;
// "off" next to a number: 90 off, 90% off, off 90, off R90, take 90 off
const OFF_NEAR_NUMBER = /\d\s*%?\s*off\b|\boff\s*(?:R\s?)?\d/i;

// Numbers that are dates and times are allowed (opening hours, "the 25th", "25 December").
const MONTH =
  "(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)";
const DATE_OR_TIME = [
  new RegExp(`\\b\\d{1,2}(?:st|nd|rd|th)?\\s+(?:to|until|and|-)?\\s*(?:\\d{1,2}(?:st|nd|rd|th)?\\s+)?${MONTH}\\b(?:\\s+\\d{4})?`, "gi"),
  new RegExp(`\\b${MONTH}\\s+\\d{1,2}(?:st|nd|rd|th)?(?:,?\\s+\\d{4})?\\b`, "gi"),
  /\b\d{4}-\d{2}-\d{2}\b/g,
  /\b\d{1,2}\/\d{1,2}\/\d{2,4}\b/g,
  /\b\d{1,2}[:h.]\d{2}\b/g,
];

// ---- words that make or hint at a price promise
const BLOCKED_WORDS = [
  /\bfree\b/i,
  /\bwaiv(?:e|es|ed|er|ers|ing)\b/i,
  /\bdiscount(?:s|ed|ing)?\b/i,
  /\brefund(?:s|ed|ing|able)?\b/i,
  /\bcredit(?:s|ed|ing)?\b(?!\s+cards?\b)/i,
  /\bcheap(?:er|est)?\b/i,
  /\bhalf[\s-]price\b/i,
  /\bspecial(?:s)?\b/i,
  /\bpromis(?:e|es|ed|ing)\b/i,
  /\bguarant(?:ee|eed|ees|y)\b/i,
  /\bon\s+the\s+house\b/i,
  /\bno\s+charge\b/i,
  /\bcomplimentary\b/i,
  /\bfor\s+nothing\b/i,
  /\bknock(?:ed|ing)?\b/i,
  /\bmoney\s+back\b/i,
];

// ---- contact and links
const PHONE = /\+?\d(?:[\s-]?\d){8,}/;
const URL_SCHEME = /\b[a-z][a-z0-9+.-]*:\/\//i;
// Bare domains and short links: bit.ly/abc, example.co.za, example.test
const BARE_DOMAIN = /\b[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)*\.[a-z]{2,24}\b(?:\/\S*)?/i;
const EMAIL = /[^\s@]+@[^\s@]+/;

function bareNumbers(text, allowedTokens) {
  let t = text;
  for (const token of allowedTokens) t = t.split(token).join(" ");
  for (const re of DATE_OR_TIME) t = t.replace(re, " ");
  const out = [];
  for (const m of t.matchAll(/\d(?:[\d ,.]*\d)?/g)) {
    if (m[0].replace(/\D/g, "").length >= 3) out.push(m[0]);
  }
  return out;
}

/**
 * Check a reply. Returns { ok, problems }.
 * An amount passes only when it is written exactly as formatRand writes an allowed amount.
 * Everything else that looks like money, a discount, a link or a contact detail fails.
 */
export function lintReply(reply, { allowedCents = [] } = {}) {
  const problems = [];
  const allowed = new Set(allowedCents.map(formatRand));
  if (typeof reply !== "string" || reply.trim().length === 0) {
    return { ok: false, problems: ["empty reply"] };
  }
  if ([...reply].length > MAX_REPLY) problems.push(`over ${MAX_REPLY} characters`);

  const allowedTokens = [];
  for (const raw of reply.match(MONEY) ?? []) {
    const token = raw.replace(/[ ,.]+$/, "");
    if (allowed.has(token)) allowedTokens.push(token);
    else problems.push(`amount not in priceFacts: ${token}`);
  }
  if (WORD_MONEY.test(reply)) problems.push("amount written in words");
  if (PERCENT.test(reply)) problems.push("percentage");
  if (OFF_NEAR_NUMBER.test(reply)) problems.push("off next to a number");
  for (const n of bareNumbers(reply, allowedTokens)) problems.push(`bare number: ${n.trim()}`);
  for (const re of BLOCKED_WORDS) if (re.test(reply)) problems.push(`blocked word: ${re.source}`);
  if (HANDOFF_WORDING.test(reply)) problems.push("hand-off wording (the server writes it)");
  if (PHONE.test(reply)) problems.push("phone number");
  if (EMAIL.test(reply)) problems.push("email address");
  if (URL_SCHEME.test(reply) || /\bwww\./i.test(reply) || BARE_DOMAIN.test(reply)) problems.push("link");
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
    if ([...summary].length > 140) problems.push("over 140 characters");
    if (PHONE.test(summary)) problems.push("phone number");
    if (EMAIL.test(summary)) problems.push("email address");
    if (URL_SCHEME.test(summary) || /\bwww\./i.test(summary) || BARE_DOMAIN.test(summary)) problems.push("link");
    if (/[<>]/.test(summary)) problems.push("markup");
    if (HANDOFF_WORDING.test(summary)) problems.push("hand-off wording");
  }
  return { ok: problems.length === 0, problems };
}
