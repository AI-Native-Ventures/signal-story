// Stub of what the server's get_job route does for one Designer job (P3-T05).
// Plan R22: owner and page text never goes into the agent prompt. The prompt files are
// static; everything about the job comes back from get_job, and owner controlled text
// sits only inside the fence there. The fence itself is the shared implementation
// (agents/ss/shared/fence.mjs, ruling R52). This file adds only what is Designer's own:
// the payload keys, the trusted header and the owner cell check (fence-format.md).

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { buildGetJobBody, sanitiseThenValidate } from "../../shared/fence.mjs";

const PACK = join(fileURLToPath(new URL(".", import.meta.url)), "..");

/** The keys inside the fenced JSON line of a Designer get_job result, in this order. */
export const FENCED_KEYS = [
  "facts",
  "listing",
  "photoFiles",
  "untrusted",
  "findingDetails",
];

/**
 * The trusted header. fillTrusted writes every value as JSON: ids and the note as JSON
 * strings, generation and tries left as bare numbers, findings as "- <json>" lines or none.
 */
export const HEADER = [
  "Job: {{JOB_ID}}",
  "Preview: {{PREVIEW_ID}}",
  "Generation: {{GENERATION}}",
  "Tries left: {{TRIES_LEFT}}",
  "Note from the team (trusted): {{ADMIN_NOTE}}",
  "Findings from your last upload (codes only, trusted):",
  "{{FINDINGS}}",
].join("\n");

export const inputSchema = JSON.parse(
  readFileSync(join(PACK, "job-input.schema.json"), "utf8"),
);

// --- the owner cell check (fence-format.md, "The owner cell check")
const SKIP_PATHS = new Set([
  "/jobId",
  "/previewId",
  "/facts/phone",
  "/facts/whatsapp",
]);
const URL_PATH = /^\/listing\/facebook\/pageUrl$/;
const CELL_ANYWHERE = /0[6-8][0-9]{8}|270?[6-8][0-9]{8}/;
// The page link: three exact shapes only (R58), everything else is refused.
const PAGE_VANITY =
  /^https:\/\/(?:www\.|m\.)?facebook\.com\/([A-Za-z0-9.]{5,50})\/?$/;
const PAGE_PROFILE_ID =
  /^https:\/\/(?:www\.)?facebook\.com\/profile\.php\?id=[0-9]{15,17}$/;
const PAGE_NEW_STYLE =
  /^https:\/\/(?:www\.)?facebook\.com\/p\/[A-Za-z0-9-]{1,80}-[0-9]{15,17}\/?$/;

function digitValue(ch) {
  const here = ch.codePointAt(0);
  let start = here;
  while (/\p{Nd}/u.test(String.fromCodePoint(start - 1))) start--;
  return (here - start) % 10;
}

// Percent-decode every %XX run, up to three times (so %2500 is seen as a NUL).
// Bytes that are not valid UTF-8 are read as single characters.
function percentDecode(s) {
  let cur = s;
  for (let i = 0; i < 3; i++) {
    const next = cur.replace(/(?:%[0-9a-fA-F]{2})+/g, (m) => {
      try {
        return decodeURIComponent(m);
      } catch {
        return m.replace(/%([0-9a-fA-F]{2})/g, (_, h) =>
          String.fromCharCode(Number.parseInt(h, 16)),
        );
      }
    });
    if (next === cur) break;
    cur = next;
  }
  return cur;
}

// Digit runs, each run joined across separators. Every character that is not a
// letter or a number keeps a run going (a colon too).
const TEXT_SEPARATOR = /[^\p{L}\p{N}]/u;
function joinedDigits(s) {
  const runs = [];
  let cur = "";
  for (const ch of s) {
    if (/\p{Nd}/u.test(ch)) cur += digitValue(ch);
    else if (!TEXT_SEPARATOR.test(ch)) {
      if (cur) runs.push(cur);
      cur = "";
    }
  }
  if (cur) runs.push(cur);
  return runs;
}

/** True when the text holds a South African mobile number in any spelling. */
export function textHasCell(text) {
  return joinedDigits(text.normalize("NFKC")).some((d) =>
    CELL_ANYWHERE.test(d),
  );
}

/** True when the page link must be refused (and so left off the site). */
export function pageUrlRefused(text) {
  const s = text.normalize("NFKC");
  // a control character, also one that only appears after decoding (%00)
  if (/\p{Cc}/u.test(percentDecode(s).normalize("NFKC"))) return true;
  const vanity = PAGE_VANITY.exec(s);
  if (vanity) return textHasCell(vanity[1]); // same function as the text fields
  // Facebook's own fixed id formats, only a link target: no phone rule (R58)
  return !(PAGE_PROFILE_ID.test(s) || PAGE_NEW_STYLE.test(s));
}

/** JSON pointers of every string that looks like an owner cell number or a refused link. */
export function cellPaths(input) {
  const hits = [];
  const visit = (v, path) => {
    if (typeof v === "string") {
      if (SKIP_PATHS.has(path)) return;
      const found = URL_PATH.test(path) ? pageUrlRefused(v) : textHasCell(v);
      if (found) hits.push(path);
    } else if (Array.isArray(v)) {
      for (const [i, x] of v.entries()) visit(x, `${path}/${i}`);
    } else if (v && typeof v === "object") {
      for (const [k, x] of Object.entries(v)) visit(x, `${path}/${k}`);
    }
  };
  visit(input, "");
  return hits;
}

/**
 * The get_job result body for one Designer job. Returns { id, body }.
 * Order: sanitise, validate the sanitised copy (schema, then the cell check), build.
 * Production passes no id; tests fix it with testId() from the shared fence module.
 */
export function buildGetJobResult(rawInput) {
  let input;
  try {
    input = sanitiseThenValidate(inputSchema, rawInput, "job input");
  } catch (e) {
    throw new Error(`job input invalid: ${e.message}`);
  }
  const cells = cellPaths(input);
  if (cells.length)
    throw new Error(
      `job input invalid: ${cells.map((p) => `${p}: looks like a cell number`).join("; ")}`,
    );
  const findings = input.findings ?? [];
  const payload = {
    facts: input.facts,
    listing: input.listing,
    photoFiles: input.photoFiles,
    untrusted: input.untrusted ?? null,
    findingDetails: findings.map(({ code, file, detail }) => ({
      code,
      file: file ?? null,
      detail: detail ?? null,
    })),
  };
  return buildGetJobBody({
    headerTemplate: HEADER,
    headerValues: {
      JOB_ID: input.jobId,
      PREVIEW_ID: input.previewId,
      GENERATION: input.generation,
      TRIES_LEFT: input.triesLeft,
      ADMIN_NOTE: input.note ?? "",
      FINDINGS: findings.map(({ code, blocking, file }) => ({
        code,
        blocking,
        ...(file ? { file } : {}),
      })),
    },
    payload,
  });
}
