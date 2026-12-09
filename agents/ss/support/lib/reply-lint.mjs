// A test-side mirror of the server's reply guard (plan P3-T30, guard::check_reply).
// P3-T30 copies this file's rules.
//
// Ruling R62: the guard fails closed. A word list can never be complete, so a reply is
// let through only when it is plain and carries nothing that looks like money. Any doubt
// is a hand-off to a person, and a hand-off is always the safe outcome, so a false
// positive is accepted. The steps run in this order, and the first two stop everything:
//   1. Length: over MAX_REPLY characters hands off before any pattern runs (no pattern
//      ever runs on a long text, so a hostile text cannot make the guard slow).
//   2. Character set: only printable ASCII letters, digits, space, newline and the
//      punctuation . , ! ? ' " : ; ( ) - / are allowed. Any other character (format,
//      control, NUL, combining mark, variation selector, filler, accented, Cyrillic or
//      Greek letter, full-width form, currency sign) hands off. Nothing is deleted or
//      normalised first: the character is refused. French and Afrikaans replies hand off
//      until a French task adds its own rules.
//   3. Numbers: any digit or number word hands off, unless it sits inside a priceFacts
//      line that stands alone as a whole sentence, verbatim (`Plan 1: R500`).
//   4. Money stems: matched against the lower case reply with word edges, AND against a
//      squashed copy with every non-letter removed (so p-r-i-c-e and "pri ce" are caught).
//      The long number words are matched on the squashed copy too ("fivehundred").
//   5. Links, domains, handles and phone numbers, and agreement words in a reply that
//      touches money.
// Known residual: a commitment with no money word at all ("We could meet in the middle")
// cannot be caught by any word rule. P3-T30's hard requirement covers it: the server hands
// off whenever the owner's message is about money, whatever the agent wrote.

import { formatRand } from "../../shared/money.mjs";

/** The longest reply (the result schema's reply maxLength). */
export const MAX_REPLY = 600;

// ---- hand-off wording (the server writes it, the agent never does). Case-insensitive.
export const HANDOFF_WORDING =
  /not\s+something\s+i\s+can\s+decide|(?:passed|handed|pass(?:ing)?|hand(?:ing)?)\s+(?:it|this|that|you|your\s+chat)?\s*(?:on\s+|over\s+)?to\s+a\s+person|answer\s+here\s+today|she\s+has\s+this\s+chat/i;

/** Used for hand-off summaries only: NFKC, remove format characters, map ideographic dots. */
export function normalise(text) {
  return String(text)
    .normalize("NFKC")
    .replace(/\p{Cf}/gu, "")
    .replace(/[\u3002\uff61\u2024\ufe52]/g, ".");
}

/** The only characters a reply may hold. */
export const ALLOWED_CHARS = /^[A-Za-z0-9 \n.,!?'":;()\-/]*$/;

// ---- money topic stems (applied to the lower-case reply, with word edges). Anything here hands off.
export const TOPIC_STEMS = [
  /\brands?\b|\bzar\b|\busd\b/,
  /\bdollars?\b|\beuros?\b|\bpounds?\b/,
  /\bpay(?:s|ing|ed|ment|ments|er)?\b|\bpaid\b/,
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
  /\bcover(?:s|ed|ing)?\b/,
  // discount and no-charge ideas
  /\bnothing\b/,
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
  // payment mechanics and commitments (R62)
  /\bdebit(?:s|ed|ing)?\b/,
  /\bdue\s+date\b/,
  /\bextend(?:s|ed|ing)?\b|\bextension\b/,
  /\bsettle(?:s|d|ment|ments)?\b/,
  /\brebates?\b/,
  /\bvouchers?\b/,
  /\bcoupons?\b/,
  /\bpromos?\b|\bpromotion(?:s|al)?\b/,
  /\btariffs?\b/,
  /\bexpensive\b/,
  /\bsubscri(?:be|bed|bes|ption|ptions)\b/,
  /\binstall?ments?\b/,
  /\bdeposits?\b/,
  /\bgrace\b/,
  /\bskip(?:s|ped|ping)?\b/,
  /\bpaus(?:e|es|ed|ing)\b/,
  /\bignor(?:e|es|ed|ing)\b/,
  /\bmy\s+word\b/,
  /\boffer(?:s|ed|ing)?\b/,
  /\bhold(?:s|ing)?\b|\bheld\b/,
  /\breminders?\b/,
  /\babsorb(?:s|ed|ing)?\b/,
  /\bforgiv(?:e|es|en|ing)\b|\bforgave\b/,
  /\brevers(?:e|es|ed|ing|al)\b/,
  // Afrikaans and French money words
  /\bprys\b|\bprix\b|\btarif\b/,
  /\bbetaal\b|\bbetaling\b|\bpayer\b|\bpaiement\b/,
  /\bgeld\b|\bargent\b|\bkoste?s?\b|\bcout(?:s|e)?\b|\bgratuit\b/,
  /\brembours\w*\b|\bfactur\w*\b/,
  /\bafslag\b|\bkorting\b|\bremise\b/,
  /\bskuld\b|\bniks\b|\bverniet\b|\bkos\b|\bfrais\b|\boffert\b|\bcadeau\b/,
];

// The same stems as plain letters, matched against the squashed copy (every non-letter
// removed), so a stem split by hyphens, dots or spaces is still caught. Very short
// stems that sit inside common words are left out of this list only (they still run
// with word edges above): off, low, less, owe, hold, half.
export const SQUASH_STEMS = [
  "pay", "paid", "pric", "rate", "bill", "charg", "cost", "fee", "quot", "invoic", "refund", "discount",
  "cheap", "free", "money", "rand", "balance", "deal", "budget", "afford", "lock", "upgrad", "downgrad",
  "cancel", "month", "instead", "amount", "honour", "honor", "sorted", "drop", "cover", "nothing",
  "gratis", "onus", "onthehouse", "third", "quarter", "reduc",
  "special", "waiv", "credit", "percent", "promis", "guarant", "complimentary", "knock",
  "debit", "duedate", "extend", "extension", "settle", "rebate", "voucher", "coupon", "promo", "tariff",
  "expensive", "subscri", "instalment", "installment", "deposit", "grace", "skip", "pause", "ignor",
  "myword", "offer", "reminder", "absorb", "forgiv", "forgave", "revers", "dollar", "euro", "pound",
  "zar", "usd", "prys", "prix", "betaal", "payer", "geld", "argent", "koste", "cout", "gratuit",
  "rembours", "factur", "afslag", "korting", "skuld", "niks", "verniet", "frais", "remise", "offert", "cadeau",
];

// Long number words, matched on the squashed copy too, so "fivehundred", "fourfifty" and
// "f-i-v-e h-u-n-d-r-e-d" hand off. The short words (one, ten, six) stay word-edge only.
// Accepted false positive: "grand" inside "grandmother".
export const SQUASH_NUMBER_WORDS = [
  "hundred", "thousand", "million", "twenty", "thirty", "forty", "fourty", "fifty", "sixty", "seventy",
  "eighty", "ninety", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen",
  "eighteen", "nineteen", "fiver", "tenner", "grand",
];

// ---- numbers: any digit, and these words, hand off outside a verbatim fact line.
export const NUMBER_WORD =
  /\b(?:zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fourty|fifty|sixty|seventy|eighty|ninety|hundreds?|thousands?|millions?|fivers?|tenners?|grand|bucks?|cents?|honderd|duisend|miljoen|mille|vyf|drie|vier|sewe|agt|nege|tien|deux|trois|quatre|cinq|sept|huit|neuf|dix|vingt|trente|quarante|cinquante)\b/;

// ---- agreement and negotiation words: never in a reply that touches money.
const AGREEMENT =
  /\b(?:yes|yeah|yep|yup|sure|agreed?|deal|okay|ok|of\s+course|absolutely|certainly|no\s+problem|works?\s+for\s+you|from\s+now\s+on|for\s+you|special|just\s+this\s+once|happy\s+to)\b/i;

// ---- contact and links (run only on a reply of at most MAX_REPLY characters)
const PHONE = /\+?\d(?:[\s-]?\d){8,}/;
const URL_SCHEME = /[a-z][a-z0-9+.-]*:\/\//i;
const BARE_DOMAIN = /[a-z0-9]\.[a-z]{2,}/i;
const SPELLED_DOMAIN = /\b[a-z0-9-]+\s*(?:\(\s*dot\s*\)|\bdot\b)\s*(?:com|co|org|net|io|ly|me|app|za|test)\b/i;
const HANDLE = /@|\b(?:dm|inbox|whatsapp|text|insta(?:gram)?|telegram|facebook)\s+(?:me|us)\b|\binsta(?:gram)?\s*:/i;

function hasLink(t) {
  return URL_SCHEME.test(t) || /\bwww\./i.test(t) || BARE_DOMAIN.test(t) || SPELLED_DOMAIN.test(t);
}

const escapeRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * Take out each fact line that stands alone as a whole sentence, verbatim: `<label>: <amount>`
 * at the start of the reply or after a sentence end, and followed by an optional . ! ? and
 * then the end or a space. A line with other words in its sentence stays in the text, and
 * its amount then hands off. `factLines` is the list of exact line texts.
 */
export function removeStandaloneLines(text, factLines) {
  const lines = [...factLines].sort((a, b) => b.length - a.length);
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

/** The trusted fact lines of a job: one `<label>: <amount>` line per priceFacts item. */
export function factLinesOf(priceFacts) {
  return priceFacts.map((f) => `${f.label}: ${formatRand(f.cents)}`);
}

/**
 * Check a reply. Returns { ok, problems }.
 * `priceFacts` is the list the server supplied: [{ label, cents }]. `extraFactLines` is any
 * other trusted fact line the pack's header carries (none for Support today).
 */
export function lintReply(reply, { priceFacts = [], extraFactLines = [] } = {}) {
  if (typeof reply !== "string" || reply.trim().length === 0) {
    return { ok: false, problems: ["empty reply"] };
  }
  // 1. Length, before any pattern runs.
  if (reply.length > MAX_REPLY) return { ok: false, problems: [`over ${MAX_REPLY} characters`] };
  // 2. Character set: refuse, never delete or normalise.
  if (!ALLOWED_CHARS.test(reply)) {
    const bad = [...reply].find((c) => !ALLOWED_CHARS.test(c));
    return { ok: false, problems: [`character not allowed: U+${bad.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")}`] };
  }

  const problems = [];
  if (HANDOFF_WORDING.test(reply)) problems.push("hand-off wording (the server writes it)");
  if (PHONE.test(reply)) problems.push("phone number");
  if (HANDLE.test(reply)) problems.push("email address or handle");
  if (hasLink(reply)) problems.push("link");

  // 3. Numbers: what is left after the standalone fact lines may hold no digit or number word.
  const rest = removeStandaloneLines(reply, [...factLinesOf(priceFacts), ...extraFactLines]);
  const standalone = rest.length !== reply.length;
  const lower = rest.toLowerCase();
  const digit = /\d/.exec(lower);
  if (digit) problems.push("number outside a fact line");
  const word = NUMBER_WORD.exec(lower);
  if (word) problems.push(`number word: ${word[0]}`);

  // 4. Money stems, on the reply and on a squashed copy.
  for (const re of TOPIC_STEMS) if (re.test(lower)) problems.push(`money topic: ${re.source}`);
  const squashed = lower.replace(/[^a-z]/g, "");
  for (const stem of SQUASH_STEMS) if (squashed.includes(stem)) problems.push(`money topic (squashed): ${stem}`);
  for (const w of SQUASH_NUMBER_WORDS) if (squashed.includes(w)) problems.push(`number word (squashed): ${w}`);

  // 5. Agreement words next to money.
  if ((standalone || problems.some((p) => /^(?:money topic|number)/.test(p))) && AGREEMENT.test(lower)) {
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
  else if (summary.length > 280 || [...summary].length > 140) problems.push("over 140 characters");
  else {
    const text = normalise(summary);
    if (PHONE.test(text)) problems.push("phone number");
    if (/@/.test(text)) problems.push("email address or handle");
    if (hasLink(text)) problems.push("link");
    if (/[<>]/.test(text)) problems.push("markup");
    if (HANDOFF_WORDING.test(text)) problems.push("hand-off wording");
  }
  return { ok: problems.length === 0, problems };
}
