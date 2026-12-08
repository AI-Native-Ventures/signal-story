// Playwright reporter for the proof run. Only added to the config when SS_PROOF_DIR is set (see playwright.config.ts).
// Appends one line per finished test to <SS_PROOF_DIR>/tests.jsonl: { title, file, status }, plus the describe path
// and the duration. `file` is relative to the test dir. The pixel comparisons themselves are in results.jsonl.
import { appendFileSync, mkdirSync } from "node:fs";
import path from "node:path";

/** The line for one finished test. Exported for the unit test. */
export function testLine(test, result, testDir) {
  // titlePath is ["", project, file, ...describes, title]; keep the describes.
  const parts = test.titlePath();
  const suite = parts.slice(3, -1).join(" > ");
  return {
    title: test.title,
    file: path.relative(testDir, test.location.file).replaceAll("\\", "/"),
    status: result.status,
    retry: result.retry ?? 0,
    suite,
    duration: result.duration,
  };
}

export default class ProofReporter {
  constructor(options = {}) {
    this.dir = options.dir ?? process.env.SS_PROOF_DIR;
    this.testDir = "";
  }

  onBegin(config) {
    this.testDir = config.projects[0]?.testDir ?? config.rootDir;
    if (this.dir) mkdirSync(this.dir, { recursive: true });
  }

  onTestEnd(test, result) {
    if (!this.dir) return;
    // A test that is about to be retried ends more than once: only its last attempt counts, so a flaky test is one
    // passed line and not a failure plus a pass. (The config sets retries: 0 today; this keeps the counts right if that changes.)
    if (result.retry < test.retries && result.status !== "passed" && result.status !== "skipped") return;
    // A test that is about to be retried ends more than once: only its last attempt counts, so a flaky test is one
    // passed line and not a failure plus a pass. (The config sets retries: 0 today; this keeps the counts right if that changes.)
    appendFileSync(path.join(this.dir, "tests.jsonl"), `${JSON.stringify(testLine(test, result, this.testDir))}\n`);
  }

  printsToStdio() {
    return false;
  }
}
