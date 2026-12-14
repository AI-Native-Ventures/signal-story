// The copy check of the screen pixel test: the visible text of a board against the visible text of its screen.
// Pixels at 0.5% let a small copy slip through on a big board, so the words must match exactly.

/** Folds every run of whitespace (nbsp included) to one space and trims. */
export function collapseText(text) {
  return text.replace(/[\s ]+/g, " ").trim();
}

/**
 * Word-level difference between the board copy and the screen copy (longest common subsequence, so a reordering shows).
 * `missing`: words the board has and the screen lacks. `extra`: words the screen has and the board lacks.
 * @returns {{ missing: string[], extra: string[] }}
 */
export function copyDiff(boardText, screenText) {
  const a = collapseText(boardText).split(" ").filter(Boolean);
  const b = collapseText(screenText).split(" ").filter(Boolean);
  // lcs[i][j]: length of the common subsequence of a[i..] and b[j..].
  const lcs = Array.from({ length: a.length + 1 }, () =>
    new Array(b.length + 1).fill(0),
  );
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      lcs[i][j] =
        a[i] === b[j]
          ? lcs[i + 1][j + 1] + 1
          : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
    }
  }
  const missing = [];
  const extra = [];
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) {
      i++;
      j++;
    } else if (lcs[i + 1][j] >= lcs[i][j + 1]) missing.push(a[i++]);
    else extra.push(b[j++]);
  }
  while (i < a.length) missing.push(a[i++]);
  while (j < b.length) extra.push(b[j++]);
  return { missing, extra };
}

/** A short failure message, or "" when the copy is the same. */
export function describeCopyDiff({ missing, extra }) {
  if (missing.length === 0 && extra.length === 0) return "";
  const quote = (words) => words.map((w) => `"${w}"`).join(" ");
  const parts = [];
  if (missing.length > 0)
    parts.push(`missing: ${quote(missing)} (on the board, not on the screen)`);
  if (extra.length > 0)
    parts.push(`extra: ${quote(extra)} (on the screen, not on the board)`);
  return `copy differs from the board, ${parts.join("; ")}`;
}
