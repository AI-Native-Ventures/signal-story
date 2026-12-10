// CSS rules of the site checker, mirrored as a lint for the Designer's example bundle.
// R76: the real gate is the Rust checker (P3-T04 and P3-T04b, crates/ss-sitecheck at
// 526897f: src/allow.rs, src/checks/css.rs). This file is NOT a second checker.
// Rulings mirrored: R71, R83, R87, R90b, R93, R94. Each function returns plain findings.

import { CHECKER, LIMITS } from "./site-tables.generated.mjs";

// Every name list and number below is read from the generated tables (the Rust source of the
// site checker), none is typed here.
export const CSS_FONT_FAMILY_NAMES = LIMITS.cssFontFamilyNames;
export const CSS_FONT_FAMILY_BYTES = LIMITS.cssFontFamilyBytes;
export const CSS_FAMILIES_PER_BUNDLE = LIMITS.cssFamiliesPerBundle;
export const CSS_FONT_FACES_PER_BUNDLE = LIMITS.cssFontFacesPerBundle;
export const CSS_CONTENT_BYTES = LIMITS.cssContentBytes;
export const CSS_PAGE_BYTES = LIMITS.cssPageBytes;
export const CSS_BUNDLE_BYTES = LIMITS.cssBundleBytes;
export const PAGE_STYLESHEET_LINKS = LIMITS.pageStylesheetLinks;
export const CSS_SHADOW_PX = LIMITS.cssShadowPx;
export const MAX_SHADOW_LAYERS = LIMITS.cssShadowLayers;
export const CSS_NESTING = LIMITS.cssNesting;

/** The css properties a Designer page may use. A custom property `--name` is allowed too. */
export const CSS_PROPERTIES = new Set(
  CHECKER.cssPropertyGroups.flatMap((g) => g.names),
);
/** Properties that never pass, named in the finding so the Designer can see why. */
export const CSS_NEVER = new Set(CHECKER.cssNeverProperties);
/** The only at-rules. `@import` and every other at-rule is refused. */
export const CSS_AT_RULES = new Set(CHECKER.cssAtRules);
/** What a `transition` or `transition-property` may name: paint and movement only. */
export const CSS_TRANSITION_PROPERTIES = new Set(
  CHECKER.cssTransitionProperties,
);
/** The only properties inside @keyframes. */
export const CSS_KEYFRAME_PROPERTIES = new Set(["transform", "opacity"]);
/** Font family words that are free, only as the exact lower case unquoted word (R93). */
export const GENERIC_FAMILIES = new Set(CHECKER.genericFamilies);
const SIZE_WORDS = new Set(CHECKER.cssSizeWords);
const HEAD_TYPES = CHECKER.cssHeadElements;
/** The only functions that may sit in a shadow value. */
const COLOR_FUNCTIONS = new Set(CHECKER.cssColorFunctions);

/** A new counter object for the whole-bundle css caps (families and @font-face rules). */
export const newCssStats = () => ({
  families: new Set(),
  fontFaces: 0,
  reported: new Set(),
});

function cssPropertyNever(name) {
  const n = name.toLowerCase().replace(/^(-webkit-|-moz-)/, "");
  return (
    CSS_NEVER.has(n) ||
    (n.startsWith("column-") && n !== "column-gap") ||
    n.startsWith("mask-")
  );
}
function cssPropertyAllowed(name) {
  const n = name.toLowerCase();
  if (n.length > 64) return false;
  if (n.startsWith("--")) return /^--[A-Za-z0-9_-]+$/.test(name);
  return CSS_PROPERTIES.has(n);
}

/** Split at a separator that is outside quotes and brackets. */
function splitTop(value, sep) {
  const parts = [];
  let depth = 0;
  let quote = null;
  let cur = "";
  for (const ch of value) {
    if (quote) {
      cur += ch;
      if (ch === quote) quote = null;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
      cur += ch;
    } else if (ch === "(" || ch === "[") {
      depth++;
      cur += ch;
    } else if (ch === ")" || ch === "]") {
      depth--;
      cur += ch;
    } else if (ch === sep && depth === 0) {
      parts.push(cur);
      cur = "";
    } else cur += ch;
  }
  parts.push(cur);
  return parts;
}
/** Whitespace separated tokens, outside quotes and brackets. */
function tokensOf(value) {
  const out = [];
  let depth = 0;
  let quote = null;
  let cur = "";
  for (const ch of value) {
    if (quote) {
      cur += ch;
      if (ch === quote) quote = null;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
      cur += ch;
    } else if (ch === "(" || ch === "[") {
      depth++;
      cur += ch;
    } else if (ch === ")" || ch === "]") {
      depth--;
      cur += ch;
    } else if (/\s/.test(ch) && depth === 0) {
      if (cur) out.push(cur);
      cur = "";
    } else cur += ch;
  }
  if (cur) out.push(cur);
  return out;
}

/**
 * The statements of one css text, read the way the checker walks it: strings end at
 * their quote or a newline, brackets must balance and nest at most 32 deep, a bracket
 * holds no ; { or } outside a string, rule blocks nest at most 32 deep.
 * Returns { errors, declarations, atRules } where a declaration is
 * { property, value, inKeyframes, selectors }.
 */
export function walkCss(css) {
  const errors = [];
  const declarations = [];
  const atRules = [];
  const blocks = [];
  const brackets = [];
  let piece = "";
  const flush = (ending) => {
    const text = piece.trim();
    piece = "";
    if (text.startsWith("@")) {
      const name = /^@([A-Za-z-]*)/.exec(text)[1].toLowerCase();
      atRules.push(name);
      if (ending === "{") return { at: name };
      return {};
    }
    if (ending === "{") return { prelude: text };
    const i = text.indexOf(":");
    if (i > 0) {
      declarations.push({
        property: text.slice(0, i).trim(),
        value: text.slice(i + 1).trim(),
        inKeyframes: blocks.some((b) => b.keyframes),
        selectors: blocks
          .filter((b) => b.prelude && !b.at)
          .map((b) => b.prelude),
      });
    }
    return {};
  };
  for (let i = 0; i < css.length; i++) {
    const ch = css[i];
    if (ch === '"' || ch === "'") {
      let j = i + 1;
      while (j < css.length && css[j] !== ch && css[j] !== "\n") j++;
      piece += css.slice(i, css[j] === ch ? j + 1 : j);
      i = css[j] === ch ? j : j - 1;
      continue;
    }
    if (ch === "(" || ch === "[") {
      brackets.push(ch);
      if (brackets.length > CSS_NESTING) {
        errors.push(`css brackets are nested more than ${CSS_NESTING} deep`);
        return { errors, declarations, atRules };
      }
      piece += ch;
    } else if (ch === ")" || ch === "]") {
      const open = brackets.pop();
      if (!open || (open === "(") !== (ch === ")")) {
        errors.push("css brackets do not balance");
        return { errors, declarations, atRules };
      }
      piece += ch;
    } else if (brackets.length && (ch === ";" || ch === "{" || ch === "}")) {
      errors.push(`css has a ${ch} inside brackets`);
      return { errors, declarations, atRules };
    } else if (ch === "{") {
      const r = flush("{");
      const parentKeyframes = blocks.some((b) => b.keyframes);
      blocks.push({
        prelude: r.prelude ?? "",
        at: r.at,
        keyframes:
          parentKeyframes ||
          r.at === "keyframes" ||
          r.at === "-webkit-keyframes",
      });
      if (blocks.length > CSS_NESTING) {
        errors.push(`css rule blocks are nested more than ${CSS_NESTING} deep`);
        return { errors, declarations, atRules };
      }
    } else if (ch === ";") flush(";");
    else if (ch === "}") {
      flush("}");
      if (!blocks.pop()) {
        errors.push("css has a } that closes nothing");
        return { errors, declarations, atRules };
      }
    } else piece += ch;
  }
  if (brackets.length) errors.push("css brackets do not balance");
  if (blocks.length) errors.push("css has a { that is never closed");
  flush(";");
  return { errors, declarations, atRules };
}

/** The flat declarations: cut at every { ; and }, no string state (a ; in a string only adds pieces). */
function flatDeclarations(css) {
  const out = [];
  let piece = "";
  const flush = () => {
    const i = piece.indexOf(":");
    if (i > 0)
      out.push({
        property: piece.slice(0, i).trim(),
        value: piece.slice(i + 1).trim(),
      });
    piece = "";
  };
  for (const ch of css) {
    if (ch === "{") piece = "";
    else if (ch === ";" || ch === "}") flush();
    else piece += ch;
  }
  if (piece.trim()) flush();
  return out;
}

/** Every plain url target in url(), src() and image-set() of one css text. */
export function cssUrlTargets(css) {
  const targets = [];
  for (const m of css.matchAll(/(?:url|src)\(/gi)) {
    const start = m.index + m[0].length;
    const close = css.indexOf(")", start);
    let arg = (close < 0 ? css.slice(start) : css.slice(start, close)).trim();
    const q = /^(["'])(.*)\1$/s.exec(arg);
    if (q) arg = q[2];
    targets.push(arg);
  }
  for (const set of css.matchAll(/image-set\(/gi)) {
    let depth = 1;
    let i = set.index + set[0].length;
    const start = i;
    while (i < css.length && depth > 0) {
      if (css[i] === "(") depth++;
      else if (css[i] === ")") depth--;
      i++;
    }
    for (const s of css.slice(start, i).matchAll(/"([^"]*)"|'([^']*)'/g))
      targets.push(s[1] ?? s[2]);
  }
  return targets;
}

/**
 * Problems in the image-set() entries (the checker's css_image_set_entry): each entry is a
 * quoted local file or a url(), then at most one resolution like 2x. A bare path is refused.
 */
export function imageSetProblems(css) {
  const out = [];
  for (const set of css.matchAll(/image-set\(/gi)) {
    let depth = 1;
    let i = set.index + set[0].length;
    const start = i;
    while (i < css.length && depth > 0) {
      if (css[i] === "(") depth++;
      else if (css[i] === ")") depth--;
      i++;
    }
    if (depth > 0) {
      out.push("an image-set( is never closed");
      continue;
    }
    for (const entry of css.slice(start, i - 1).split(",")) {
      const t = entry.replace(/^[ \n]+|[ \n]+$/g, "");
      let rest;
      if (t[0] === '"' || t[0] === "'") {
        const close = t.indexOf(t[0], 1);
        if (close < 0) {
          out.push("a css string in image-set( is never closed");
          continue;
        }
        rest = t.slice(close + 1);
      } else if (/^url\(/i.test(t)) {
        const close = t.indexOf(")");
        rest = close < 0 ? "" : t.slice(close + 1);
      } else {
        out.push(
          `an image-set( entry must be a quoted local file or a url(): ${t}`,
        );
        continue;
      }
      const tokens = rest.split(/\s+/).filter(Boolean);
      if (
        tokens.length > 1 ||
        (tokens.length === 1 && !/^[0-9.]+x$/.test(tokens[0]))
      )
        out.push(`an image-set( entry may only add a resolution like 2x: ${t}`);
    }
  }
  return out;
}

const familyKey = (item) => {
  const t = item.trim();
  const q = /^(["'])(.*)\1$/s.exec(t);
  return q ? q[2] : t;
};

function isFontSize(token) {
  const head = token.split("/")[0].toLowerCase();
  if (SIZE_WORDS.has(head)) return true;
  if (/^(calc|clamp|min|max)\(/.test(head)) return true;
  return /^[+-]?(\d*\.)?\d+(px|em|rem|pt|pc|in|cm|mm|q|%|ex|ch|vw|vh|vmin|vmax|cap|lh|rlh|ic)$/.test(
    head,
  );
}
/** The family part of a `font` shorthand: everything after the size and an optional line height. */
function shorthandFamily(value) {
  const tokens = tokensOf(value);
  const at = tokens.findIndex(isFontSize);
  if (at < 0) return tokens.join(" ");
  let rest = tokens.slice(at + 1);
  const sizeToken = tokens[at];
  if (sizeToken.includes("/")) {
    if (sizeToken.endsWith("/") && rest.length) rest = rest.slice(1);
  } else if (rest[0]?.startsWith("/")) {
    rest = rest[0] === "/" ? rest.slice(2) : rest.slice(1);
  }
  return rest.join(" ");
}

const UNIT_PX = {
  px: 1,
  em: 16,
  rem: 16,
  pt: 96 / 72,
  pc: 16,
  in: 96,
  cm: 96 / 2.54,
  mm: 96 / 25.4,
  q: 96 / 101.6,
};

/** Does a token start like a number (starts_numeric in the checker)? */
const startsNumeric = (t) => /^([0-9.+]|-[0-9.])/.test(t);
/** Split a css length into its number and unit: "12.5px" gives [12.5, "px"] (split_number). */
function splitNumber(t) {
  const m =
    /^[+-]?(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+|[0-9]+\.(?![0-9]))(?:[eE][+-]?[0-9]+)?/.exec(
      t,
    );
  if (!m) return null;
  const n = Number(m[0].replace(/\.$/, ""));
  return Number.isNaN(n) ? null : [n, t.slice(m[0].length)];
}
/** A css length in px, or null (length_px in the checker). */
function lengthPx(token) {
  const parts = splitNumber(token);
  if (!parts) return null;
  const [n, unit] = parts;
  const u = unit.toLowerCase();
  if (u === "") return n === 0 ? 1 * n : null;
  return u in UNIT_PX ? n * UNIT_PX[u] : null;
}

/** Findings for one shadow value. */
function shadowFindings(property, value, label) {
  const out = [];
  if (/var\(/i.test(value)) return [`${label}: ${property} may not use var()`];
  const layers = splitTop(value, ",");
  if (layers.length > MAX_SHADOW_LAYERS)
    out.push(`${label}: ${property} has more than ${MAX_SHADOW_LAYERS} layers`);
  for (const layer of layers) {
    const lengths = [];
    for (const token of tokensOf(layer)) {
      const open = token.indexOf("(");
      if (open >= 0) {
        const fn = token.slice(0, open).toLowerCase();
        if (!COLOR_FUNCTIONS.has(fn)) {
          out.push(
            `${label}: ${property} may only hold plain lengths and colours: ${token}`,
          );
          return out;
        }
      } else if (startsNumeric(token)) lengths.push(token);
    }
    // offset-x offset-y blur spread: blur and spread are the third and fourth length
    for (const token of lengths.slice(2)) {
      const px = lengthPx(token);
      if (px === null) {
        out.push(
          `${label}: ${property} blur and spread must be in px, em, rem, pt, pc, in, cm, mm or q (or a plain 0): ${token}`,
        );
        return out;
      }
      if (Math.abs(px) > CSS_SHADOW_PX) {
        out.push(
          `${label}: ${property} has a blur or spread over ${CSS_SHADOW_PX} px: ${token}`,
        );
        return out;
      }
    }
  }
  return out;
}

/** Findings for one transition or transition-property value (paint and movement only). */
function transitionFindings(property, value, label) {
  const out = [];
  if (/var\(/i.test(value)) return [`${label}: ${property} may not use var()`];
  const TIMING =
    /^(ease|ease-in|ease-out|ease-in-out|linear|step-start|step-end|normal|reverse|alternate)$|^(cubic-bezier|steps)\(|^[+-]?(\d*\.)?\d+m?s$/i;
  for (const layer of splitTop(value, ",")) {
    const words = tokensOf(layer).filter((t) => !TIMING.test(t));
    const names =
      property.toLowerCase() === "transition-property"
        ? tokensOf(layer)
        : words;
    if (names.length === 0) {
      out.push(`${label}: ${property} names no property, which means all`);
      continue;
    }
    for (const name of names) {
      if (!CSS_TRANSITION_PROPERTIES.has(name.toLowerCase())) {
        out.push(
          `${label}: ${property} may only name transform, opacity, color, background-color, border-color, outline-color, text-decoration-color, fill, stroke or none, not ${name}`,
        );
      }
    }
  }
  return out;
}

/** The family counting for one font-family value or the family part of a font shorthand. */
function familyFindings(property, familyText, wholeValue, label, stats) {
  const out = [];
  const items = splitTop(familyText, ",").filter((x) => x.trim() !== "");
  if (items.length > CSS_FONT_FAMILY_NAMES)
    out.push(
      `${label}: ${property} has more than ${CSS_FONT_FAMILY_NAMES} names`,
    );
  // the byte cap is on the whole value, size and weight of a font shorthand included
  if (Buffer.byteLength(wholeValue) > CSS_FONT_FAMILY_BYTES)
    out.push(
      `${label}: ${property} is longer than ${CSS_FONT_FAMILY_BYTES} bytes`,
    );
  for (const item of items) {
    const t = item.trim();
    if (GENERIC_FAMILIES.has(t)) continue;
    stats.families.add(familyKey(t));
  }
  return out;
}

/**
 * One css text (a style element, a style attribute or a .css file).
 * No comment at all, no backslash, no @import, no `//` anywhere (R71, R83), only printable
 * ASCII plus space and newline, every url(), src() and image-set() argument a plain local
 * path (and never an svg file), only the listed properties and at-rules (R87), the value
 * caps (R90b, R93), brackets that balance, and the bundle-wide family and @font-face caps
 * counted in `stats`. `onUrl(target)` sees every plain url target.
 */
export function checkCss(
  css,
  {
    label = "css",
    resource = () => [],
    stats = newCssStats(),
    onUrl = () => {},
  } = {},
) {
  const out = [];
  if (css.includes("\\")) out.push(`${label}: css may not contain a backslash`);
  if (css.includes("/*"))
    out.push(`${label}: css may not contain a comment, /* is refused`);
  if (/[^\x20-\x7e\n]/.test(css))
    out.push(
      `${label}: css may hold only printable ascii, space and newline (no tab, no invisible character)`,
    );
  if (/@import/i.test(css)) out.push(`${label}: @import is not allowed in css`);
  if (css.includes("//"))
    out.push(`${label}: css may not contain // anywhere, comments included`);
  for (const t of cssUrlTargets(css)) {
    if (!/^[A-Za-z0-9_\-./]+$/.test(t))
      out.push(`${label}: a css url must be a plain local path, not ${t}`);
    else if (/\.svg$/i.test(t))
      out.push(
        `${label}: an svg file may only be used by an img (src or srcset) or an icon link, not by css: ${t}`,
      );
    else {
      out.push(...resource(t, `${label} url`));
      onUrl(t);
    }
  }
  for (const e of imageSetProblems(css)) out.push(`${label}: ${e}`);
  const { errors, declarations, atRules } = walkCss(css);
  for (const e of errors) out.push(`${label}: ${e}`);
  for (const at of atRules) {
    if (!CSS_AT_RULES.has(at))
      out.push(
        `${label}: the css at-rule @${at} is not allowed, only @media, @keyframes and @font-face`,
      );
    if (at === "font-face") stats.fontFaces++;
  }
  if (
    stats.fontFaces > CSS_FONT_FACES_PER_BUNDLE &&
    !stats.reported.has("faces")
  ) {
    stats.reported.add("faces");
    out.push(
      `${label}: more than ${CSS_FONT_FACES_PER_BUNDLE} @font-face rules in the bundle`,
    );
  }
  for (const d of flatDeclarations(css)) {
    if (!cssPropertyAllowed(d.property)) {
      const never = cssPropertyNever(d.property) ? " (never allowed)" : "";
      out.push(
        `${label}: the css property ${d.property} is not allowed${never}`,
      );
    }
  }
  for (const d of declarations) {
    const p = d.property.toLowerCase();
    const value = d.value.replace(/\s*!important\s*$/i, "");
    if (d.inKeyframes && !CSS_KEYFRAME_PROPERTIES.has(p))
      out.push(
        `${label}: @keyframes may only hold transform and opacity, not ${d.property}`,
      );
    if (p === "display" && d.selectors.some((s) => headTypeSelector(s))) {
      out.push(
        `${label}: display may not be set on head, title, meta, link, style or script`,
      );
    }
    if (p === "font-family" || p === "font") {
      if (/var\(/i.test(value))
        out.push(`${label}: ${d.property} may not use var()`);
      out.push(
        ...familyFindings(
          d.property,
          p === "font" ? shorthandFamily(value) : value,
          value,
          label,
          stats,
        ),
      );
    }
    if (p === "content") {
      if (/var\(/i.test(value)) out.push(`${label}: content may not use var()`);
      if (/attr\(/i.test(value))
        out.push(`${label}: content may not use attr()`);
      if (Buffer.byteLength(value) > CSS_CONTENT_BYTES)
        out.push(`${label}: content is longer than ${CSS_CONTENT_BYTES} bytes`);
    }
    if (p === "box-shadow" || p === "text-shadow")
      out.push(...shadowFindings(p, value, label));
    if (p === "transition" || p === "transition-property")
      out.push(...transitionFindings(p, value, label));
  }
  if (
    stats.families.size > CSS_FAMILIES_PER_BUNDLE &&
    !stats.reported.has("families")
  ) {
    stats.reported.add("families");
    out.push(
      `${label}: more than ${CSS_FAMILIES_PER_BUNDLE} font families in the bundle`,
    );
  }
  for (const s of css.matchAll(/"([^"]*)"|'([^']*)'/g)) {
    const v = s[1] ?? s[2];
    if (v.includes(":") || v.startsWith("//"))
      out.push(`${label}: a css string holds a colon or starts with //: ${v}`);
  }
  return out;
}

/** True when a selector names head, title, meta, link, style or script as a type selector. */
export function headTypeSelector(selector) {
  const bare = selector
    .replace(/\[[^\]]*\]/g, "")
    .replace(/"[^"]*"|'[^']*'/g, "");
  return HEAD_TYPES.some((t) =>
    new RegExp(`(?<![\\w.#:-])${t}(?![\\w-])`, "i").test(bare),
  );
}
