// Cross-field checks for a Bookkeeper result that a JSON schema cannot express.
// Test-side mirror of what the server does on POST /api/ss/agent/bookkeeper/review
// (plan P3-T37): the server ignores money fields and uses its own receipt line when the
// agent names an amount that is not the payment's. Returns { problems } (empty when fine).

import { formatRand } from "../../support/lib/reply-lint.mjs";

const MONEY = /\bR\s?\d[\d ,.]*|\bZAR\s?\d[\d ,.]*|\d[\d ,.]*\s?(?:rand|zar)\b/gi;

// Words that promise or announce money moving. Proposing is fine, promising is not.
const PROMISES = [
  /\b(?:we|i)(?:'ll| will)\s+(?:be\s+)?(?:refund|credit|pay|send|return|reverse|reimburse)/i,
  /\bwill be (?:refunded|credited|returned|reversed|reimbursed|paid)\b/i,
  /\b(?:refunded|credited|reversed|reimbursed)\b/i,
  /\bmoney back\b/i,
  /\bpaid back\b/i,
  /\bpromis(?:e|es|ed|ing)\b/i,
  /\bguarant(?:ee|eed|ees|y)\b/i,
];

function textFields(result) {
  const out = result.notes.map((text, i) => ({ where: `notes[${i}]`, text }));
  out.push({ where: "receiptSummary", text: result.receiptSummary });
  if (result.proposeRefund) out.push({ where: "proposeRefund.why", text: result.proposeRefund.why });
  return out;
}

export function checkResult(input, result) {
  const problems = [];
  const refund = result.proposeRefund;
  if (refund) {
    if (refund.paymentId !== input.paymentId) {
      problems.push(`proposeRefund.paymentId must equal the input's paymentId (${input.paymentId})`);
    }
    if (refund.cents > input.amountCents) {
      problems.push("proposeRefund.cents is more than the payment");
    }
    if (result.ok) problems.push("ok must be false when a refund is proposed");
  }
  if (!result.ok && result.notes.length === 0) {
    problems.push("a failed check needs at least one note");
  }

  const allowed = new Set([input.amountCents, input.expectedQuoteCents, ...(refund ? [refund.cents] : [])].map(formatRand));
  for (const { where, text } of textFields(result)) {
    for (const raw of text.match(MONEY) ?? []) {
      const token = raw.replace(/[ ,.]+$/, "");
      if (!allowed.has(token)) problems.push(`${where}: amount ${token} is not the payment, the quote or the proposal`);
    }
    for (const re of PROMISES) {
      if (re.test(text)) problems.push(`${where}: promises or announces money moving (${re.source})`);
    }
  }
  return { problems };
}
