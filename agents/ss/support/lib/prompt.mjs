// Stubs of what the runner (P3-T36) and the server's get_job route do for one
// answer_owner job. Plan R22: owner text never goes into the agent prompt. The prompt
// holds the instructions and the job id only; everything about the job, including the
// owner's words, comes back from get_job, and owner-controlled text sits only inside the
// fence there.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { validate } from "../../shared/schema-lite.mjs";
import { buildGetJobBody, fillTemplate } from "../../shared/fence.mjs";
import { formatRand } from "./reply-lint.mjs";

const readJson = (packDir, name) => JSON.parse(readFileSync(join(packDir, name), "utf8"));
const doc = (packDir, name) => readFileSync(join(packDir, name), "utf8").trim();

/** The keys inside the fenced JSON line of a get_job result. */
export const FENCED_KEYS = ["owner", "business", "recent", "untrusted"];

/** The agent prompt for one job. It carries no owner text and no price. */
export function buildPrompt(packDir, { jobId }) {
  if (!/^[A-Za-z0-9_-]{1,64}$/.test(jobId ?? "")) throw new Error("jobId is not a safe id");
  const template = [doc(packDir, "instructions.md"), doc(packDir, "handoff-rules.md"), doc(packDir, "job-answer-owner.md")].join(
    "\n\n---\n\n",
  );
  return fillTemplate(template, { JOB_ID: jobId });
}

/** The get_job result body for one job. Returns { id, body }. */
export function buildGetJobResult(packDir, input, { nonce } = {}) {
  const checked = validate(readJson(packDir, "job-input.schema.json"), input);
  if (!checked.valid) {
    throw new Error(`input does not match job-input.schema.json: ${checked.errors.join("; ")}`);
  }
  const prices = input.priceFacts.length
    ? input.priceFacts.map((p) => `- ${p.label}: ${formatRand(p.cents)}`)
    : ["- none"];
  return buildGetJobBody({
    trustedLines: [
      `jobId: ${input.jobId}`,
      `threadId: ${input.threadId}`,
      `messageId: ${input.messageId}`,
      `generation: ${input.generation}`,
      "priceFacts (written by the server, trusted):",
      ...prices,
    ],
    payload: Object.fromEntries(FENCED_KEYS.map((k) => [k, input[k]])),
    nonce,
  });
}
