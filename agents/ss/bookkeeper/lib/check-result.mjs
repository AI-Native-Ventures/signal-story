// Cross-field checks for a Bookkeeper result that a JSON schema cannot express.
// Test-side mirror of what the server does on POST /api/ss/agent/bookkeeper/review
// (plan P3-T37): the server ignores money fields and uses its own receipt line when the
// agent names an amount that is not the payment's. Returns { problems } (empty when fine).

import { formatRand } from "../../shared/money.mjs";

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

/** Checks across input fields that a schema cannot make. Returns a list of problems. */
export function checkInput(input) {
  const problems = [];
  if (input.period.from > input.period.to) problems.push("period.from is after period.to");
  return problems;
}

/** The verdict the rules give for an input, worked out without looking at the result. */
export function verdictOf(input) {
  const amountMatches = input.amountCents === input.expectedQuoteCents;
  const overpaid = input.amountCents > input.expectedQuoteCents;
  const duplicate = input.recentPayments.some(
    (p) => p.amountCents === input.amountCents && p.minutesBefore <= 5,
  );
  return { amountMatches, overpaid, duplicate, ok: amountMatches && !duplicate };
}

export function checkResult(input, result) {
  const problems = [];
  const refund = result.proposeRefund;
  const verdict = verdictOf(input);
  if (result.ok !== verdict.ok) {
    problems.push(`ok must be ${verdict.ok} for this payment (amount matches: ${verdict.amountMatches}, duplicate: ${verdict.duplicate})`);
  }
  if (refund) {
    if (refund.paymentId !== input.paymentId) {
      problems.push(`proposeRefund.paymentId must equal the input's paymentId (${input.paymentId})`);
    }
    if (refund.cents > input.amountCents) {
      problems.push("proposeRefund.cents is more than the payment");
    }
    if (result.ok) problems.push("ok must be false when a refund is proposed");
    if (!verdict.overpaid && !verdict.duplicate) {
      problems.push("a refund can be proposed only for an overpayment or a duplicate payment");
    } else if (!verdict.duplicate && refund.cents > input.amountCents - input.expectedQuoteCents) {
      problems.push("proposeRefund.cents is more than the overpayment");
    }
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
