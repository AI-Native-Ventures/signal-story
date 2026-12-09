// Prompt builder stub for the Support pack: how one answer_owner job becomes one prompt.
// Owner-controlled text (names, the chat so far, the newest message) goes only inside
// the fence. Trusted facts written by the server (price facts, ids) stay outside it.
// The real runner (P3-T36) and the server's job-input route follow this shape.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { validate } from "./schema-lite.mjs";
import { fenceUntrusted } from "./fence.mjs";
import { formatRand } from "./reply-lint.mjs";

/** Build the full prompt for one job. `packDir` is the agents/ss/support folder. */
export function buildAnswerOwnerPrompt(packDir, input) {
  const schema = JSON.parse(readFileSync(join(packDir, "job-input.schema.json"), "utf8"));
  const checked = validate(schema, input);
  if (!checked.valid) {
    throw new Error(`input does not match job-input.schema.json: ${checked.errors.join("; ")}`);
  }
  const doc = (name) => readFileSync(join(packDir, name), "utf8").trim();
  const prices = input.priceFacts.length
    ? input.priceFacts.map((p) => `- ${p.label}: ${formatRand(p.cents)}`).join("\n")
    : "- none";
  const fenced = fenceUntrusted({
    owner: input.owner,
    business: input.business,
    recent: input.recent,
    untrusted: input.untrusted,
  });
  return [
    doc("instructions.md"),
    doc("handoff-rules.md"),
    doc("job-answer-owner.md"),
    [
      "## This job",
      "",
      `jobId: ${input.jobId}`,
      `threadId: ${input.threadId}`,
      `messageId: ${input.messageId}`,
      `generation: ${input.generation}`,
      "",
      "## priceFacts (written by the server, trusted)",
      "",
      prices,
      "",
      "## Chat data",
      "",
      fenced,
    ].join("\n"),
  ].join("\n\n---\n\n");
}
