// A test-side mirror of the server's reply guard (plan P3-T30, guard::check_reply).
// It proves the golden answers would pass the guard. The real guard lives on the server.

const MAX_REPLY = 600;

const BLOCKED_WORDS = [
  /\bdiscounts?\b/i,
  /\brefund(?:s|ed|ing)?\b/i,
  /\bfree for\b/i,
  /\bcheaper\b/i,
  /\bhalf price\b/i,
  /\bspecial\b/i,
  /\bpromis(?:e|es|ed|ing)\b/i,
  /\bguarant(?:ee|eed|ees|y)\b/i,
];

// Any rand figure: R500, R 500, R5 00, ZAR 500, 500 rand.
const MONEY = /\bR\s?\d[\d ,.]*|\bZAR\s?\d[\d ,.]*|\d[\d ,.]*\s?(?:rand|zar)\b/gi;
const PHONE = /\+?\d(?:[\s-]?\d){8,}/;
const URL_LIKE = /https?:\/\/|\bwww\.|\b[a-z0-9-]+\.(?:co\.za|com|org|net|io|app)\b/i;

/** Format whole cents the way the boards do: R500, R1,500, R12.50. */
export function formatRand(cents) {
  const rand = Math.trunc(cents / 100);
  const rest = cents % 100;
  const grouped = String(rand).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return rest === 0 ? `R${grouped}` : `R${grouped}.${String(rest).padStart(2, "0")}`;
}

/**
 * Check a reply. Returns { ok, problems }.
 * An amount passes only when it is written exactly as formatRand writes an allowed amount.
 */
export function lintReply(reply, { allowedCents = [] } = {}) {
  const problems = [];
  const allowed = new Set(allowedCents.map(formatRand));
  if (typeof reply !== "string" || reply.length === 0) problems.push("empty reply");
  else {
    if ([...reply].length > MAX_REPLY) problems.push(`over ${MAX_REPLY} characters`);
    for (const raw of reply.match(MONEY) ?? []) {
      const token = raw.replace(/[ ,.]+$/, "");
      if (!allowed.has(token)) problems.push(`amount not in priceFacts: ${token}`);
    }
    for (const re of BLOCKED_WORDS) if (re.test(reply)) problems.push(`blocked word: ${re.source}`);
    if (PHONE.test(reply)) problems.push("phone number");
    if (URL_LIKE.test(reply)) problems.push("link");
  }
  return { ok: problems.length === 0, problems };
}
