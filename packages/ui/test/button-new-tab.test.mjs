import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

// Button `newTab`: a link that opens in a new tab must also carry rel="noopener noreferrer", and only a link that can be
// followed has them (a disabled link has no href). The behaviour in a page is covered by
// portals/client/src/screens/Preview.test.tsx ("Open my website").

const tsx = readFileSync(
  path.join(
    path.dirname(fileURLToPath(import.meta.url)),
    "..",
    "src",
    "buttons",
    "Button.tsx",
  ),
  "utf8",
);

test("newTab sets target and rel together, on the link branch only, and not on a disabled link", () => {
  assert.match(
    tsx,
    /\{\.\.\.\(newTab && !disabled\s*\?\s*\{ target: "_blank", rel: "noopener noreferrer" \}\s*:\s*\{\}\)\}/,
  );
  assert.equal((tsx.match(/target: "_blank"/g) ?? []).length, 1);
});
