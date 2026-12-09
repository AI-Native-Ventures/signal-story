// The untrusted fence: how owner-controlled text is shown to an agent.
//
// Format (the server must produce the same shape for GET job-input):
//   BEGIN_LINE
//   | <line of pretty-printed JSON>      every inside line starts with "| "
//   END_LINE
// The inside is JSON, so a newline in the owner's text becomes the two characters \n
// and cannot start a new line. Every inside line also starts with "| ", so no line the
// owner writes can ever equal END_LINE, which is the only line that ends the block.
// Line breaks of every kind, control characters and invisible direction marks are
// removed first, and the word UNTRUSTED is defanged so text cannot imitate a marker.
//
// Used by agents/ss/support and agents/ss/bookkeeper (the coordinator may move it
// to a shared folder once both packs are merged).

export const BEGIN_LINE = "===== BEGIN UNTRUSTED DATA FROM THE OWNER =====";
export const END_LINE = "===== END UNTRUSTED DATA FROM THE OWNER =====";

const LINE_BREAKS = /\r\n|[\r\u0085\u2028\u2029\u000b\u000c]/g;
// Control characters except newline and tab, bidirectional controls, zero-width characters, BOM.
const INVISIBLE = /[\u0000-\u0008\u000e-\u001f\u007f\u200b-\u200f\u202a-\u202e\u2060-\u2064\u2066-\u2069\ufeff]/g;

/** Make one string safe to place inside the fence. */
export function neutralise(text) {
  return String(text)
    .replace(LINE_BREAKS, "\n")
    .replace(INVISIBLE, "")
    .replace(/untrusted/gi, (m) => `${m.toLowerCase()}_`);
}

function deepNeutralise(value) {
  if (typeof value === "string") return neutralise(value);
  if (Array.isArray(value)) return value.map(deepNeutralise);
  if (value && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [neutralise(k), deepNeutralise(v)]));
  }
  return value;
}

/** Wrap any JSON-able value in the fence. Returns the whole block, begin line to end line. */
export function fenceUntrusted(value) {
  const body = JSON.stringify(deepNeutralise(value), null, 2)
    .split("\n")
    .map((line) => `| ${line}`);
  return [BEGIN_LINE, ...body, END_LINE].join("\n");
}
