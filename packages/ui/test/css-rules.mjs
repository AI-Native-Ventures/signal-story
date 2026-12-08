// A small CSS reader for the static rule checks (test/library-rules.test.mjs). Not a full parser: it understands comments,
// strings are not used in component CSS, and blocks nest to any depth (@media, @supports, @layer), which is what the old
// regular expression (one nesting level) could not do.

export const stripComments = (css) => css.replace(/\/\*[\s\S]*?\*\//g, "");

/**
 * Every style rule (a block whose prelude is not an at-rule) with the at-rules it sits inside, outermost first.
 * @param {string} css
 * @returns {Array<{ selector: string, body: string, within: string[] }>}
 */
export function rules(css) {
  const text = stripComments(css);
  const out = [];
  const stack = []; // { prelude, start, isRule }
  let prelude = "";
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (ch === "{") {
      const trimmed = prelude.trim();
      stack.push({ prelude: trimmed, start: i + 1, isRule: !trimmed.startsWith("@") });
      prelude = "";
    } else if (ch === "}") {
      const block = stack.pop();
      if (block?.isRule) {
        out.push({
          selector: block.prelude,
          body: text.slice(block.start, i).trim(),
          within: stack.map((b) => b.prelude),
        });
      }
      prelude = "";
    } else if (ch === ";" && stack.every((b) => !b.isRule)) {
      // A statement between rules (@import, @charset): not part of the next prelude.
      prelude = "";
    } else {
      prelude += ch;
    }
  }
  if (stack.length !== 0) throw new Error("unbalanced braces in CSS");
  return out;
}

const HOVER_MEDIA = /^@media[^{]*\(\s*hover\s*:\s*hover\s*\)/;

/** Rules with a real `:hover` that are not inside `@media (hover: hover)`. A `[data-preview="hover"]` twin has no `:hover`. */
export function hoverOutsideMedia(css) {
  return rules(css).filter((r) => /:hover\b/.test(r.selector) && !r.within.some((w) => HOVER_MEDIA.test(w)));
}

/** Selectors of rules whose selector holds `:hover` or `:active` and none of the `skip` fragments (and is not a story-only preview selector). */
export function feedbackWithout(css, skip) {
  return rules(css)
    .filter((r) => /:(hover|active)\b/.test(r.selector))
    .flatMap((r) => r.selector.split(",").map((s) => s.trim()))
    .filter((s) => /:(hover|active)\b/.test(s) && !skip.some((frag) => s.includes(frag)));
}
