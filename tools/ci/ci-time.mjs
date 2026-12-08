// CI wall-clock budget check for Signal Story.
// New file, Signal Story's own (all rights reserved). Node built-ins only.
//
// Library: p90(durationsMinutes) and overBudget(durationsMinutes, budget = 10).
// CLI: node tools/ci/ci-time.mjs
//   Reads the last 7 days of pull_request runs of ci.yml through `gh` (the latest attempt of each run, by its own
//   duration), prints the p90 and the slowest 5 runs, exits 1 when p90 is over the budget.

import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export const BUDGET_MINUTES = 10;

/** Nearest-rank 90th percentile: sort ascending, index ceil(0.9 * n) - 1. */
export function p90(durationsMinutes) {
  if (durationsMinutes.length === 0) return 0;
  const sorted = [...durationsMinutes].sort((a, b) => a - b);
  return sorted[Math.ceil(0.9 * sorted.length) - 1];
}

/** True when the p90 is strictly above the budget. An empty list is never over. */
export function overBudget(durationsMinutes, budget = BUDGET_MINUTES) {
  if (durationsMinutes.length === 0) return false;
  return p90(durationsMinutes) > budget;
}

/**
 * Keep finished run attempts from the last `days` days, with the attempt's own duration in minutes.
 *
 * A rerun keeps the run's `createdAt` and moves `updatedAt` to the end of the rerun, so `updatedAt - createdAt` counts
 * the hours somebody waited before pressing "re-run" as CI time (PR 17, attempt 2: 37 minutes for a 1.4 minute run).
 * The attempt's own start is `startedAt` (GitHub's `run_started_at`, which restarts with each attempt), so the
 * duration is `updatedAt - startedAt`. `createdAt` is only the fallback for a record that has no `startedAt`.
 * Cancelled and unfinished attempts are skipped. `gh run list` returns the latest attempt of each run, so an earlier
 * attempt that was replaced by a rerun is not in the list.
 */
export function toDurations(runs, now = Date.now(), days = 7) {
  const cutoff = now - days * 24 * 60 * 60 * 1000;
  return runs
    .filter((r) => r.conclusion && r.conclusion !== "cancelled")
    .map((r) => ({ ...r, start: r.startedAt || r.createdAt }))
    .filter((r) => Date.parse(r.start) >= cutoff)
    .map((r) => ({
      createdAt: r.start,
      url: r.url,
      attempt: r.attempt,
      minutes: (Date.parse(r.updatedAt) - Date.parse(r.start)) / 60000,
    }))
    .filter((r) => Number.isFinite(r.minutes) && r.minutes >= 0);
}

export function report(durations) {
  const minutes = durations.map((d) => d.minutes);
  const slowest = [...durations].sort((a, b) => b.minutes - a.minutes).slice(0, 5);
  const over = overBudget(minutes);
  const lines = [
    `CI runs in the last 7 days: ${durations.length}`,
    `p90: ${p90(minutes).toFixed(1)} min (budget ${BUDGET_MINUTES} min): ${over ? "OVER BUDGET" : "ok"}`,
    "Slowest 5 runs:",
    ...slowest.map((d) => `  ${d.minutes.toFixed(1)} min  ${d.createdAt}  ${d.url ?? ""}${d.attempt > 1 ? ` (attempt ${d.attempt})` : ""}`.trimEnd()),
  ];
  return { text: lines.join("\n"), over };
}

function main() {
  const out = execFileSync(
    "gh",
    [
      "run", "list",
      "--workflow", "ci.yml",
      "--event", "pull_request",
      "--limit", "100",
      "--json", "attempt,createdAt,startedAt,updatedAt,conclusion,url",
    ],
    { encoding: "utf8" },
  );
  const { text, over } = report(toDurations(JSON.parse(out)));
  console.log(text);
  if (process.env.GITHUB_STEP_SUMMARY) {
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, `### CI time\n\n\`\`\`\n${text}\n\`\`\`\n`);
  }
  process.exit(over ? 1 : 0);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
