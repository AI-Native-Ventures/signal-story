// Stubs of what the runner (P3-T37) and the server's get_job route do for one
// review_payment job. Plan R22: client text never goes into the agent prompt. The prompt
// holds the instructions and the job id only. get_job returns the payment data inside
// the fence, so every field is read as data.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { validate } from "../../shared/schema-lite.mjs";
import { buildGetJobBody, fillTemplate } from "../../shared/fence.mjs";

const readJson = (packDir, name) => JSON.parse(readFileSync(join(packDir, name), "utf8"));
const doc = (packDir, name) => readFileSync(join(packDir, name), "utf8").trim();

/** The keys inside the fenced JSON line of a get_job result (every input field but jobId). */
export const FENCED_KEYS = [
  "paymentId",
  "generation",
  "amountCents",
  "period",
  "daysCovered",
  "ofDays",
  "reference",
  "invoiceNumber",
  "expectedQuoteCents",
  "recentPayments",
];

/** The agent prompt for one job. It carries no payment data. */
export function buildPrompt(packDir, { jobId }) {
  if (!/^[A-Za-z0-9_-]{1,64}$/.test(jobId ?? "")) throw new Error("jobId is not a safe id");
  const template = [doc(packDir, "instructions.md"), doc(packDir, "job-review-payment.md")].join("\n\n---\n\n");
  return fillTemplate(template, { JOB_ID: jobId });
}

/** The get_job result body for one job. Returns { id, body }. */
export function buildGetJobResult(packDir, input, { nonce } = {}) {
  const checked = validate(readJson(packDir, "job-input.schema.json"), input);
  if (!checked.valid) {
    throw new Error(`input does not match job-input.schema.json: ${checked.errors.join("; ")}`);
  }
  return buildGetJobBody({
    trustedLines: [`jobId: ${input.jobId}`],
    payload: Object.fromEntries(FENCED_KEYS.map((k) => [k, input[k]])),
    nonce,
  });
}
