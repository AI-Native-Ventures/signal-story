// P1-T16 fix round 1: every failure code a connection check can leave on an account has words on the screen.
// The codes are read from the relay's own source (`failed("...")` outside the test modules), so a new code that is
// added there without a line in `connDetail.problem` fails here instead of showing "The last check did not pass."
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const connections = path.resolve(
  here,
  "../../../../crates/buzz-relay/src/ss/connections",
);

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
let problemText;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    window: dom.window,
  });
  ({ problemText } = await import("./ConnDetail.tsx"));
});

/** The codes the relay's checks and the check framework fail with. */
function relayCodes() {
  const codes = new Set();
  for (const name of readdirSync(connections)) {
    if (!name.endsWith(".rs") || name.endsWith("_tests.rs")) continue;
    const text = readFileSync(path.join(connections, name), "utf8");
    const code = text.split(
      /#\[cfg\(test\)\]\s*(?:pub\(crate\)\s+)?mod\s+\w+\s*\{/,
    )[0];
    for (const match of code.matchAll(/failed\("([a-z_]+)"\)/g)) {
      codes.add(match[1]);
    }
  }
  return [...codes].sort();
}

test("every failure code the relay can record has its own words", () => {
  const codes = relayCodes();
  assert.ok(
    codes.length >= 20,
    `the walk found the relay's codes: ${codes.join(", ")}`,
  );
  const generic = problemText("a_code_nobody_knows");
  const missing = codes.filter((code) => problemText(code) === generic);
  assert.deepEqual(missing, [], `no words for: ${missing.join(", ")}`);
});

test("the words are plain sentences with no em dash and no raw code", () => {
  for (const code of relayCodes()) {
    const words = problemText(code);
    assert.ok(words.length > 10, code);
    assert.ok(!words.includes("\u2014"), `${code}: ${words}`);
    assert.ok(!words.includes("_"), `${code}: ${words}`);
  }
});

test("an unknown or missing code shows the generic line", () => {
  assert.equal(problemText(undefined), problemText("another_unknown"));
  assert.equal(problemText("another_unknown"), "The last check did not pass.");
});
