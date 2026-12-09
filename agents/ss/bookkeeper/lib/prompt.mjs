// Stubs of what the runner (P3-T37) and the server's get_job route do for one
// review_payment job. Plan R22: client text never goes into the agent prompt. The prompt
// holds the instructions and the job id only. get_job returns the payment data inside
// the fence, so every field is read as data.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { buildGetJobBody, fillTemplate, sanitiseThenValidate } from "../../shared/fence.mjs";
import { checkInput } from "./check-result.mjs";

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

const HEADER = "jobId: {{JOB_ID}}";

/** The agent prompt for one job. It carries no payment data. */
export function buildPrompt(packDir, { jobId }) {
  if (!/^[A-Za-z0-9_-]{1,64}$/.test(jobId ?? "")) throw new Error("jobId is not a safe id");
  const template = [doc(packDir, "instructions.md"), doc(packDir, "job-review-payment.md")].join("\n\n---\n\n");
  return fillTemplate(template, { JOB_ID: jobId });
}

/** The get_job result body for one job. Returns { id, body }. */
export function buildGetJobResult(packDir, rawInput) {
  // Sanitise first, validate the sanitised copy, then build from that copy.
  const input = sanitiseThenValidate(readJson(packDir, "job-input.schema.json"), rawInput, "input");
  const problems = checkInput(input);
  if (problems.length) throw new Error(`input is not consistent: ${problems.join("; ")}`);
  return buildGetJobBody({
    headerTemplate: HEADER,
    headerValues: { JOB_ID: input.jobId },
    payload: Object.fromEntries(FENCED_KEYS.map((k) => [k, input[k]])),
  });
}
