// Stubs of what the runner (P3-T36) and the server's get_job route do for one
// answer_owner job. Plan R22: owner text never goes into the agent prompt. The prompt
// holds the instructions and the job id only; everything about the job, including the
// owner's words, comes back from get_job, and owner-controlled text sits only inside the
// fence there.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { buildGetJobBody, fillTemplate, sanitiseThenValidate } from "../../shared/fence.mjs";
import { formatRand } from "../../shared/money.mjs";

const readJson = (packDir, name) => JSON.parse(readFileSync(join(packDir, name), "utf8"));
const doc = (packDir, name) => readFileSync(join(packDir, name), "utf8").trim();

/** The keys inside the fenced JSON line of a get_job result. */
export const FENCED_KEYS = ["owner", "business", "recent", "untrusted"];

// The trusted header of a get_job result. Every value is written as JSON by fillTrusted.
const HEADER = [
  "jobId: {{JOB_ID}}",
  "threadId: {{THREAD_ID}}",
  "messageId: {{MESSAGE_ID}}",
  "generation: {{GENERATION}}",
  "priceFacts:",
  "{{PRICE_FACTS}}",
].join("\n");

/** The agent prompt for one job. It carries no owner text and no price. */
export function buildPrompt(packDir, { jobId }) {
  if (!/^[A-Za-z0-9_-]{1,64}$/.test(jobId ?? "")) throw new Error("jobId is not a safe id");
  const template = [doc(packDir, "instructions.md"), doc(packDir, "handoff-rules.md"), doc(packDir, "job-answer-owner.md")].join(
    "\n\n---\n\n",
  );
  return fillTemplate(template, { JOB_ID: jobId });
}

/** The get_job result body for one job. Returns { id, body }. */
export function buildGetJobResult(packDir, rawInput) {
  // Sanitise first, validate the sanitised copy, then build from that copy.
  const input = sanitiseThenValidate(readJson(packDir, "job-input.schema.json"), rawInput, "input");
  return buildGetJobBody({
    headerTemplate: HEADER,
    headerValues: {
      JOB_ID: input.jobId,
      THREAD_ID: input.threadId,
      MESSAGE_ID: input.messageId,
      GENERATION: input.generation,
      PRICE_FACTS: input.priceFacts.map((p) => ({ label: p.label, cents: p.cents, amount: formatRand(p.cents) })),
    },
    payload: Object.fromEntries(FENCED_KEYS.map((k) => [k, input[k]])),
  });
}
