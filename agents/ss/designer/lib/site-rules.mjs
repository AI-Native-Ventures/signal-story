// R76: the real gate is the Rust site checker (P3-T04, crates/ss-sitecheck). This file is
// a lint for the Designer's example bundle only, NOT a second checker; do not chase its
// looseness. A later sweep runs the example through ss-sitecheck itself.
//
// A pure JS mirror of the site checker's strict allow-list, for the Designer's example
// bundle (P3-T05). The real checker is crates/ss-sitecheck (P3-T04, branch
// p3/t04-sitecheck: src/checks/html.rs, urls.rs, files.rs, rulings R59, R61, R71, R73,
// R74). This file is NOT the checker. It exists so the pack's example bundle and its
// prompt rules are tested without a Rust build. When P3-T04 exports its exact attribute
// table, a later sweep makes this file import it instead of the list below.
//
// Each function returns a list of plain findings (strings). An empty list means the
// bundle passes. Everything not named here is refused (allow-list, fail closed).

/** Hard limits per page (R73). */
export const MAX_ELEMENTS = 10000;
export const MAX_DEPTH = 64;
/** `<meta charset>` must end inside this many bytes from the start of the page. */
export const CHARSET_WINDOW = 1024;
/** Most url(#...) references per page, and most children in a mask, clipPath, pattern, marker or filter (R83). */
export const MAX_URL_REFS = 200;
export const MAX_CHILDREN = 200;
/** Most svg elements on one page, summed over every svg on it (R87). */
export const MAX_SVG_ELEMENTS = 2000;
/** Most layers in a box-shadow or text-shadow (R87). */
export const MAX_SHADOW_LAYERS = 4;
const CONTAINERS = new Set(["mask", "clippath", "pattern", "marker", "filter"]);
/** The one accepted viewport content, with all whitespace taken out. */
export const VIEWPORT = "width=device-width,initial-scale=1";

/** Elements a page may never hold. `script` and svg `use` are here too (R59, R73). */
export const BANNED = new Set([
  "script",
  "plaintext",
  "xmp",
  "noembed",
  "noframes",
  "noscript",
  "iframe",
  "frame",
  "frameset",
  "object",
  "embed",
  "applet",
  "base",
  "math",
  "template",
  "textarea",
  "form",
  "input",
  "video",
  "audio",
  "source",
  "track",
  "area",
  "map",
]);

/** The only elements inside `<svg>`. There is no `use` (R73). */
export const SVG_ELEMENTS = new Set([
  "svg",
  "g",
  "path",
  "circle",
  "rect",
  "line",
  "polyline",
  "polygon",
  "ellipse",
  "defs",
  "lineargradient",
  "radialgradient",
  "stop",
  "clippath",
  "mask",
  "symbol",
]);

export const HEAD_ELEMENTS = new Set(["meta", "title", "link", "style"]);

export const VOID_ELEMENTS = new Set([
  "area",
  "base",
  "br",
  "col",
  "embed",
  "hr",
  "img",
  "input",
  "link",
  "meta",
  "param",
  "source",
  "track",
  "wbr",
]);

/** Attributes any element may carry (R74). `aria-*` and `data-*` are allowed too. */
export const GLOBAL_ATTRIBUTES = new Set([
  "id",
  "class",
  "style",
  "lang",
  "dir",
  "title",
  "hidden",
  "tabindex",
  "role",
]);

/** The normal per element HTML attributes (R74). */
export const HTML_ATTRIBUTES = new Set([
  "href",
  "src",
  "srcset",
  "sizes",
  "alt",
  "width",
  "height",
  "loading",
  "decoding",
  "rel",
  "type",
  "name",
  "content",
  "charset",
  "media",
  "for",
  "http-equiv",
]);

/** SVG presentation and geometry attributes (R74). No `href`, no `xlink:href`. */
export const SVG_ATTRIBUTES = new Set([
  "xmlns",
  "viewbox",
  "preserveaspectratio",
  "focusable",
  "d",
  "x",
  "y",
  "x1",
  "y1",
  "x2",
  "y2",
  "cx",
  "cy",
  "r",
  "rx",
  "ry",
  "width",
  "height",
  "points",
  "transform",
  "fill",
  "fill-opacity",
  "fill-rule",
  "clip-rule",
  "stroke",
  "stroke-width",
  "stroke-linecap",
  "stroke-linejoin",
  "stroke-miterlimit",
  "stroke-dasharray",
  "stroke-dashoffset",
  "stroke-opacity",
  "opacity",
  "offset",
  "stop-color",
  "stop-opacity",
  "gradientunits",
  "gradienttransform",
  "clip-path",
  "mask",
  "color",
  "display",
  "visibility",
]);

const EM_DASH = "\u2014";

/** Strict text: no byte order mark, no control character except tab, LF, CR, form feed. */
export function checkText(text, label) {
  const out = [];
  if (text.startsWith("﻿")) out.push(`${label}: starts with a byte order mark`);
  for (const ch of text) {
    const c = ch.codePointAt(0);
    if (
      (c < 0x20 || (c >= 0x7f && c <= 0x9f)) &&
      ![0x09, 0x0a, 0x0d, 0x0c].includes(c)
    ) {
      out.push(
        `${label}: has the control character U+${c.toString(16).toUpperCase().padStart(4, "0")}`,
      );
      break;
    }
  }
  return out;
}

/** Percent-encode everything but A-Z a-z 0-9 - _ . ~ (so a space is %20). */
const encodeComponent = (s) =>
  [...Buffer.from(s, "utf8")]
    .map((b) =>
      /[A-Za-z0-9\-_.~]/.test(String.fromCharCode(b))
        ? String.fromCharCode(b)
        : `%${b.toString(16).toUpperCase().padStart(2, "0")}`,
    )
    .join("");

/**
 * The external link targets a page may use, derived from the business facts:
 * tel, wa.me, wa.me with the one greeting "Hi <business name>", mailto, the page link.
 */
export function allowedExternalLinks(facts) {
  const set = new Set();
  const phone = (facts.phone ?? "").trim();
  if (phone) set.add(`tel:${phone}`);
  const wa = (facts.whatsapp ?? "").trim().replace(/^\+/, "");
  if (/^[0-9]+$/.test(wa)) {
    set.add(`https://wa.me/${wa}`);
    const name = (facts.name ?? "").trim();
    if (name)
      set.add(`https://wa.me/${wa}?text=${encodeComponent(`Hi ${name}`)}`);
  }
  if (facts.email) set.add(`mailto:${facts.email.trim()}`);
  if (facts.facebookUrl) set.add(facts.facebookUrl.trim());
  return set;
}

// ------------------------------------------------------------------- css

/**
 * The css properties a Designer page may use (R87), the same 208 names as
 * ss_sitecheck::allow::CSS_PROPERTIES (branch p3/t04b-sitecheck-budget). A custom
 * property `--name` is allowed too. Anything else is refused.
 */
export const CSS_PROPERTIES = new Set([
  "display",
  "position",
  "top",
  "right",
  "bottom",
  "left",
  "inset",
  "inset-block",
  "inset-block-start",
  "inset-block-end",
  "inset-inline",
  "inset-inline-start",
  "inset-inline-end",
  "z-index",
  "float",
  "clear",
  "overflow",
  "overflow-x",
  "overflow-y",
  "visibility",
  "box-sizing",
  "width",
  "height",
  "min-width",
  "min-height",
  "max-width",
  "max-height",
  "aspect-ratio",
  "margin",
  "margin-top",
  "margin-right",
  "margin-bottom",
  "margin-left",
  "margin-block",
  "margin-block-start",
  "margin-block-end",
  "margin-inline",
  "margin-inline-start",
  "margin-inline-end",
  "padding",
  "padding-top",
  "padding-right",
  "padding-bottom",
  "padding-left",
  "padding-block",
  "padding-block-start",
  "padding-block-end",
  "padding-inline",
  "padding-inline-start",
  "padding-inline-end",
  "object-fit",
  "object-position",
  "vertical-align",
  "order",
  "cursor",
  "pointer-events",
  "user-select",
  "scroll-behavior",
  "scroll-margin-top",
  "scroll-padding-top",
  "table-layout",
  "caption-side",
  "empty-cells",
  "list-style",
  "list-style-type",
  "list-style-position",
  "content",
  "flex",
  "flex-basis",
  "flex-direction",
  "flex-flow",
  "flex-grow",
  "flex-shrink",
  "flex-wrap",
  "align-content",
  "align-items",
  "align-self",
  "justify-content",
  "justify-items",
  "justify-self",
  "place-content",
  "place-items",
  "place-self",
  "gap",
  "row-gap",
  "grid-gap",
  "grid-row-gap",
  "grid",
  "grid-area",
  "grid-auto-columns",
  "grid-auto-flow",
  "grid-auto-rows",
  "grid-column",
  "grid-column-end",
  "grid-column-start",
  "grid-row",
  "grid-row-end",
  "grid-row-start",
  "grid-template",
  "grid-template-areas",
  "grid-template-columns",
  "grid-template-rows",
  "font",
  "font-family",
  "font-size",
  "font-style",
  "font-weight",
  "font-variant",
  "font-display",
  "src",
  "unicode-range",
  "letter-spacing",
  "line-height",
  "word-spacing",
  "text-align",
  "text-decoration",
  "text-decoration-color",
  "text-decoration-line",
  "text-decoration-style",
  "text-decoration-thickness",
  "text-underline-offset",
  "text-transform",
  "text-indent",
  "text-overflow",
  "text-shadow",
  "white-space",
  "word-break",
  "overflow-wrap",
  "word-wrap",
  "hyphens",
  "direction",
  "text-size-adjust",
  "-webkit-text-size-adjust",
  "-webkit-font-smoothing",
  "-moz-osx-font-smoothing",
  "color",
  "opacity",
  "accent-color",
  "background",
  "background-attachment",
  "background-clip",
  "background-color",
  "background-image",
  "background-origin",
  "background-position",
  "background-position-x",
  "background-position-y",
  "background-repeat",
  "background-size",
  "fill",
  "fill-opacity",
  "stroke",
  "stroke-width",
  "stroke-linecap",
  "stroke-linejoin",
  "stroke-opacity",
  "border",
  "border-top",
  "border-right",
  "border-bottom",
  "border-left",
  "border-color",
  "border-style",
  "border-width",
  "border-top-color",
  "border-right-color",
  "border-bottom-color",
  "border-left-color",
  "border-top-style",
  "border-right-style",
  "border-bottom-style",
  "border-left-style",
  "border-top-width",
  "border-right-width",
  "border-bottom-width",
  "border-left-width",
  "border-radius",
  "border-top-left-radius",
  "border-top-right-radius",
  "border-bottom-left-radius",
  "border-bottom-right-radius",
  "border-collapse",
  "border-spacing",
  "outline",
  "outline-color",
  "outline-offset",
  "outline-style",
  "outline-width",
  "box-shadow",
  "transform",
  "transform-origin",
  "translate",
  "rotate",
  "scale",
  "transition",
  "transition-delay",
  "transition-duration",
  "transition-property",
  "transition-timing-function",
  "animation",
  "animation-delay",
  "animation-direction",
  "animation-duration",
  "animation-fill-mode",
  "animation-iteration-count",
  "animation-name",
  "animation-play-state",
  "animation-timing-function",
]);
/** Properties that never pass, named in the finding so the Designer can see why. */
export const CSS_NEVER = new Set([
  "filter",
  "backdrop-filter",
  "mix-blend-mode",
  "clip-path",
  "columns",
  "mask",
]);
/** The only at-rules (R87). `@import` and every other at-rule is refused. */
export const CSS_AT_RULES = new Set([
  "media",
  "keyframes",
  "-webkit-keyframes",
  "font-face",
]);

function cssPropertyNever(name) {
  const n = name.toLowerCase().replace(/^(-webkit-|-moz-)/, "");
  return CSS_NEVER.has(n) || n.startsWith("column-") || n.startsWith("mask-");
}
function cssPropertyAllowed(name) {
  const n = name.toLowerCase();
  if (n.length > 64) return false;
  if (n.startsWith("--")) return /^--[A-Za-z0-9_-]+$/.test(name);
  return CSS_PROPERTIES.has(n);
}
/** Layers of a shadow value: the commas at parenthesis depth 0, plus one. */
function shadowLayers(value) {
  let depth = 0;
  let layers = 1;
  for (const ch of value) {
    if (ch === "(") depth++;
    else if (ch === ")") depth--;
    else if (ch === "," && depth === 0) layers++;
  }
  return layers;
}
/**
 * The declarations of one css text, found the way the checker finds them: cut the text at
 * every { ; and }, no string or comment state; a piece that ends at ; or } or at the end
 * and holds a colon is a declaration.
 */
function cssDeclarations(css) {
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

/**
 * One css text (a style element, a style attribute or a .css file).
 * No comment at all, no backslash, no @import, no `//` anywhere (R71, R83), only printable
 * ASCII plus space and newline, and every url(), src() and image-set() argument is a
 * plain local path of letters, digits, _ - . and / that is a file in the bundle.
 */
export function checkCss(css, { label = "css", resource = () => [] } = {}) {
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
  const targets = [];
  // every url( and src( : the argument runs to the next ) and must be a plain path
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
  for (const t of targets) {
    if (!/^[A-Za-z0-9_\-./]+$/.test(t))
      out.push(`${label}: a css url must be a plain local path, not ${t}`);
    else out.push(...resource(t, `${label} url`));
  }
  for (const at of css.matchAll(/@([A-Za-z-]*)/g)) {
    if (!CSS_AT_RULES.has(at[1].toLowerCase()))
      out.push(
        `${label}: the css at-rule @${at[1]} is not allowed, only @media, @keyframes and @font-face`,
      );
  }
  for (const d of cssDeclarations(css)) {
    if (!cssPropertyAllowed(d.property)) {
      const never = cssPropertyNever(d.property) ? " (never allowed)" : "";
      out.push(
        `${label}: the css property ${d.property} is not allowed${never}`,
      );
    }
    if (/^(box-shadow|text-shadow)$/i.test(d.property)) {
      if (/var\(/i.test(d.value))
        out.push(`${label}: ${d.property} may not use var()`);
      if (shadowLayers(d.value) > MAX_SHADOW_LAYERS)
        out.push(
          `${label}: ${d.property} has more than ${MAX_SHADOW_LAYERS} layers`,
        );
    }
  }
  for (const s of css.matchAll(/"([^"]*)"|'([^']*)'/g)) {
    const v = s[1] ?? s[2];
    if (v.includes(":") || v.startsWith("//"))
      out.push(`${label}: a css string holds a colon or starts with //: ${v}`);
  }
  return out;
}

// ------------------------------------------------------------------ pages

const NAME = /^[a-zA-Z][a-zA-Z0-9-]*/;

/** Read one start tag at `i` (which is at `<`). Returns { name, attrs, end, selfClose } or { error }. */
function readStartTag(html, i) {
  const m = NAME.exec(html.slice(i + 1, i + 80));
  if (!m) return { error: "a < that does not start a tag" };
  const name = m[0].toLowerCase();
  let p = i + 1 + m[0].length;
  const attrs = [];
  for (;;) {
    while (/\s/.test(html[p] ?? "")) p++;
    if (p >= html.length) return { error: `<${name}> is never finished` };
    if (html[p] === ">") return { name, attrs, end: p + 1, selfClose: false };
    if (html[p] === "/" && html[p + 1] === ">")
      return { name, attrs, end: p + 2, selfClose: true };
    const an = /^[^\s"'<>/=]+/.exec(html.slice(p));
    if (!an) return { error: `<${name}> has a stray character` };
    p += an[0].length;
    let value = "";
    let q = p;
    while (/\s/.test(html[q] ?? "")) q++;
    if (html[q] === "=") {
      q++;
      while (/\s/.test(html[q] ?? "")) q++;
      const quote = html[q];
      if (quote === '"' || quote === "'") {
        const close = html.indexOf(quote, q + 1);
        if (close < 0)
          return { error: `<${name}> has an attribute value that never ends` };
        value = html.slice(q + 1, close);
        p = close + 1;
      } else {
        const u = /^[^\s"'=<>`]+/.exec(html.slice(q));
        if (!u) return { error: `<${name}> has an empty unquoted value` };
        value = u[0];
        p = q + u[0].length;
      }
    }
    attrs.push({ name: an[0].toLowerCase(), value });
  }
}

const PLACEHOLDER =
  /\[[A-Z][A-Z0-9 _&-]{2,40}\]|\{\{[^}]{0,80}\}\}|lorem\s+ipsum/i;

/**
 * One html page.
 * `names` is the set of file paths in the bundle, `facts` is { name, phone, whatsapp, email?, facebookUrl? }.
 */
export function checkPage(html, { file, facts, names }) {
  const out = [];
  const bad = (m) => out.push(`${file}: ${m}`);
  out.push(...checkText(html, file));
  const links = allowedExternalLinks(facts);
  const dir = file.includes("/")
    ? file.slice(0, file.lastIndexOf("/") + 1)
    : "";

  // a resource (image, stylesheet, css url): a local file in the bundle, nothing else
  const resource = (raw, what, { fragment = false } = {}) => {
    const r = [];
    if (raw !== raw.trim() || /[\\\t\n\r]/.test(raw))
      return [
        `${file}: ${what} has hidden characters, spaces around it or a backslash: ${raw}`,
      ];
    if (fragment && raw.startsWith("#")) return r;
    if (raw === "") return [`${file}: ${what} is empty`];
    if (raw.startsWith("/") || raw.includes(":"))
      return [`${file}: ${what} must be a local file, not ${raw}`];
    if (/[?#]/.test(raw))
      return [`${file}: ${what} may not have a query or fragment: ${raw}`];
    let target;
    try {
      target = decodeURIComponent(raw);
    } catch {
      return [`${file}: ${what} is not a valid path: ${raw}`];
    }
    const full = dir + target;
    if (!names.has(full))
      r.push(
        `${file}: ${what} points at a file that is not in the bundle: ${raw}`,
      );
    return r;
  };
  const link = (raw) => {
    if (raw !== raw.trim() || /[\\\t\n\r]/.test(raw))
      return bad(`link has hidden characters: ${raw}`);
    if (raw.startsWith("#")) return undefined;
    if (raw.startsWith("//") || raw.includes(":")) {
      if (!links.has(raw))
        bad(`external link is not one derived from the business facts: ${raw}`);
      return undefined;
    }
    const path = raw.split("#")[0];
    if (/\?/.test(path)) return bad(`local link has a query: ${raw}`);
    out.push(...resource(path, "link"));
    return undefined;
  };

  let i = 0;
  const stack = [];
  let elements = 0;
  let seenDoctype = false;
  const seen = { html: 0, head: 0, body: 0 };
  let svgDepth = 0;
  let containerKids = 0;
  let svgElements = 0;
  const urlRefs = html.match(/url\(\s*["']?#/gi)?.length ?? 0;
  if (urlRefs > MAX_URL_REFS)
    bad(`more than ${MAX_URL_REFS} url(#...) references`);
  let headChildren = 0;
  let charsetOk = false;
  let viewports = 0;
  let viewportOk = false;
  let titleText = null;
  let hiddenDepth = null;
  let h1 = null;
  let h1HasName = false;
  const visible = [];
  const name = (facts.name ?? "").toLowerCase();

  const lead = html.match(/^\s*/)[0].length;
  const dt = /^<!doctype html>/i.exec(html.slice(lead));
  if (!dt) {
    bad("the page must start with <!doctype html>");
    return out;
  }
  seenDoctype = true;
  i = lead + dt[0].length;

  while (i < html.length) {
    const lt = html.indexOf("<", i);
    const text = html.slice(i, lt < 0 ? html.length : lt);
    if (text.trim()) {
      if (stack.length === 0) bad("text outside <html>");
      visible.push(text);
      if (h1 && hiddenDepth === null) h1.text += text;
    }
    if (lt < 0) break;
    i = lt;
    if (html.startsWith("<!", i) || html.startsWith("<?", i)) {
      bad("comments, CDATA, <! and <? constructs are not allowed");
      return out;
    }
    if (html.startsWith("</", i)) {
      const m = /^<\/([a-zA-Z][a-zA-Z0-9-]*)\s*>/.exec(html.slice(i, i + 80));
      if (!m) {
        bad("a malformed end tag");
        return out;
      }
      const closing = m[1].toLowerCase();
      const top = stack.at(-1);
      if (VOID_ELEMENTS.has(closing))
        bad(`</${closing}> ends an element that has no content`);
      else if (!top) bad(`</${closing}> closes nothing`);
      else if (top.name !== closing) {
        bad(`</${closing}> does not close the open <${top.name}>`);
        return out;
      } else {
        stack.pop();
        if (closing === "svg") svgDepth--;
        if (hiddenDepth !== null && stack.length < hiddenDepth)
          hiddenDepth = null;
        if (closing === "h1" && h1) {
          if (hiddenDepth === null && h1.text.toLowerCase().includes(name))
            h1HasName = true;
          h1 = null;
        }
      }
      i += m[0].length;
      continue;
    }
    const tag = readStartTag(html, i);
    if (tag.error) {
      bad(tag.error);
      return out;
    }
    i = tag.end;
    const { name: el, attrs } = tag;
    elements++;
    if (elements > MAX_ELEMENTS) {
      bad(`more than ${MAX_ELEMENTS} elements`);
      return out;
    }
    const parent = stack.at(-1)?.name;
    if (stack.length && CONTAINERS.has(parent)) {
      containerKids++;
      if (containerKids === MAX_CHILDREN + 1)
        bad(
          `more than ${MAX_CHILDREN} children in masks, clip paths, patterns, markers and filters on the page`,
        );
    }
    if (parent === "head") headChildren++;
    const inSvg = svgDepth > 0 || el === "svg";
    if (inSvg && ++svgElements === MAX_SVG_ELEMENTS + 1)
      bad(`more than ${MAX_SVG_ELEMENTS} svg elements on the page`);
    if (BANNED.has(el)) bad(`<${el}> is not allowed`);
    else if (inSvg && !SVG_ELEMENTS.has(el))
      bad(`<${el}> is not allowed inside svg`);
    if (el === "html") {
      if (stack.length) bad("<html> in the wrong place");
      seen.html++;
    } else if (!stack.length) bad(`<${el}> is outside <html>`);
    else if (el === "head" || el === "body") {
      if (parent !== "html") bad(`<${el}> must be directly inside <html>`);
      seen[el]++;
    } else if (parent === "html")
      bad(`<${el}> must be inside <head> or <body>`);
    else if (parent === "head" && !HEAD_ELEMENTS.has(el))
      bad(`<${el}> is not allowed inside <head>`);
    else if (
      HEAD_ELEMENTS.has(el) &&
      el !== "style" &&
      !stack.some((s) => s.name === "head")
    )
      bad(`<${el}> is only allowed inside <head>`);

    // attributes (R74): an allow-list, anything else is refused
    for (const a of attrs) {
      const n = a.name;
      if (n.startsWith("on"))
        bad(`the ${n} attribute is not allowed, pages run no JavaScript`);
      else if (
        !(
          GLOBAL_ATTRIBUTES.has(n) ||
          n.startsWith("aria-") ||
          n.startsWith("data-") ||
          (inSvg ? SVG_ATTRIBUTES.has(n) : HTML_ATTRIBUTES.has(n))
        )
      ) {
        bad(`the ${n} attribute is not allowed on <${el}>`);
      }
      if (/^\s*(javascript|data|vbscript):/i.test(a.value))
        bad(`the ${n} attribute holds a script or data url`);
      if (inSvg && /url\(/i.test(a.value)) {
        for (const u of a.value.matchAll(
          /url\(\s*["']?([^)"']*)["']?\s*\)/gi,
        )) {
          if (!u[1].startsWith("#"))
            bad(`svg ${n} must point at a local #id, not ${u[1]}`);
        }
      }
      if (n === "style")
        out.push(
          ...checkCss(a.value, { label: `${file} style attribute`, resource }),
        );
      if (n === "href" && el === "a") link(a.value);
      if (n === "src" && el === "img")
        out.push(...resource(a.value, "img src"));
      if (n === "srcset")
        for (const entry of a.value.split(","))
          if (entry.trim())
            out.push(...resource(entry.trim().split(/\s+/)[0], "srcset image"));
    }
    const attr = (n) => attrs.find((a) => a.name === n)?.value;

    if (el === "img" && attr("alt") === undefined)
      bad("an image without an alt attribute");
    if (el === "link") {
      const rel = (attr("rel") ?? "").trim().toLowerCase();
      if (!["stylesheet", "icon", "apple-touch-icon"].includes(rel))
        bad("<link> rel must be exactly stylesheet, icon or apple-touch-icon");
      const href = attr("href");
      if (href === undefined) bad("a <link> needs a local href");
      else {
        out.push(...resource(href, "link href"));
        if (rel === "stylesheet" && !/\.css$/i.test(href))
          bad(`a stylesheet link must point at a .css file, not ${href}`);
      }
    }
    if (el === "meta") {
      const eq = attr("http-equiv");
      if (eq !== undefined) {
        const content = attr("content") ?? "";
        if (
          eq.trim().toLowerCase() !== "content-type" ||
          !/charset\s*=\s*["']?utf-8["']?\s*$/i.test(content)
        ) {
          bad(
            `<meta http-equiv="${eq}"> is not allowed, only a content-type naming utf-8`,
          );
        }
      }
      if ((attr("name") ?? "").trim().toLowerCase() === "viewport") {
        viewports++;
        if ((attr("content") ?? "").replace(/\s+/g, "") === VIEWPORT)
          viewportOk = true;
      }
      if (attr("charset") !== undefined) {
        if (
          attr("charset").trim().toLowerCase() === "utf-8" &&
          headChildren === 1 &&
          parent === "head" &&
          lt < CHARSET_WINDOW
        )
          charsetOk = true;
        else
          bad(
            "<meta charset> must be utf-8, the first element of <head>, inside the first 1024 bytes",
          );
      }
    }
    const hides = attrs.some(
      (a) =>
        a.name === "hidden" ||
        (a.name === "aria-hidden" && a.value.trim().toLowerCase() === "true") ||
        (a.name === "style" &&
          /display:none|visibility:hidden/.test(
            a.value.replace(/\s+/g, "").toLowerCase(),
          )),
    );

    if (el === "style" || el === "title") {
      const close = new RegExp(`</${el}\\s*>`, "i").exec(html.slice(i));
      if (!close) {
        bad(`<${el}> is never closed`);
        return out;
      }
      const body = html.slice(i, i + close.index);
      if (body.includes("<")) bad(`there is a < inside <${el}>`);
      if (el === "style")
        out.push(
          ...checkCss(body, { label: `${file} style element`, resource }),
        );
      else {
        if (parent !== "head") bad("<title> is only allowed inside <head>");
        titleText = body;
      }
      i += close.index + close[0].length;
      continue;
    }

    if (VOID_ELEMENTS.has(el)) continue;
    if (tag.selfClose) {
      if (!inSvg)
        bad(`<${el}/> is not allowed, close the element with an end tag`);
      continue;
    }
    stack.push({ name: el });
    if (stack.length > MAX_DEPTH) {
      bad(`tags are nested more than ${MAX_DEPTH} deep`);
      return out;
    }
    if (el === "svg") svgDepth++;
    if (hides && hiddenDepth === null) hiddenDepth = stack.length;
    if (el === "h1" && !h1) h1 = { text: "" };
  }

  if (stack.length) bad(`<${stack.at(-1).name}> is never closed`);
  if (!seenDoctype) bad("the page must start with <!doctype html>");
  for (const k of ["html", "head", "body"])
    if (seen[k] !== 1) bad(`the page must have exactly one explicit <${k}>`);
  if (!charsetOk)
    bad('no <meta charset="utf-8"> as the first element in <head>');
  if (viewports !== 1 || !viewportOk)
    bad(
      "exactly one viewport meta with content width=device-width, initial-scale=1",
    );
  if (titleText === null || !titleText.toLowerCase().includes(name))
    bad("the business name is not in <title>");
  if (!h1HasName) bad("the business name is not in a visible <h1>");
  const words = visible.join(" ").replace(/\s+/g, " ");
  const ph = PLACEHOLDER.exec(words);
  if (ph) bad(`placeholder text left in the page: ${ph[0]}`);
  if (words.includes(EM_DASH)) bad("an em-dash in the words");
  return out;
}

// ---------------------------------------------------------------- the bundle

/**
 * Every file of a bundle: `files` is a Map of path to Buffer. Pages and css files are
 * read; no .js file, no .json file but the root manifest.json, only the named kinds.
 */
export function checkBundle(files, facts) {
  const out = [];
  const names = new Set(files.keys());
  for (const [path, bytes] of files) {
    const ext = path.includes(".")
      ? path.slice(path.lastIndexOf(".") + 1).toLowerCase()
      : "";
    if (["js", "mjs", "cjs", "jsx", "ts", "wasm"].includes(ext))
      out.push(`${path}: no JavaScript files`);
    else if (ext === "json") {
      if (path !== "manifest.json")
        out.push(`${path}: no .json file except the root manifest.json`);
    } else if (ext === "html") {
      let text;
      try {
        text = new TextDecoder("utf-8", {
          fatal: true,
          ignoreBOM: true,
        }).decode(bytes);
      } catch {
        out.push(`${path}: is not valid UTF-8`);
        continue;
      }
      out.push(...checkPage(text, { file: path, facts, names }));
    } else if (ext === "css") {
      let text;
      try {
        text = new TextDecoder("utf-8", {
          fatal: true,
          ignoreBOM: true,
        }).decode(bytes);
      } catch {
        out.push(`${path}: is not valid UTF-8`);
        continue;
      }
      out.push(...checkText(text, path));
      const dir = path.includes("/")
        ? path.slice(0, path.lastIndexOf("/") + 1)
        : "";
      const resource = (raw, what) => {
        if (raw.startsWith("#")) return [];
        if (raw.startsWith("//") || raw.includes(":") || /[\\?]/.test(raw))
          return [`${path}: ${what} must be a local file: ${raw}`];
        return names.has(dir + raw)
          ? []
          : [
              `${path}: ${what} points at a file that is not in the bundle: ${raw}`,
            ];
      };
      out.push(...checkCss(text, { label: path, resource }));
    } else if (!["png", "jpg", "jpeg", "webp", "avif", "gif"].includes(ext)) {
      out.push(`${path}: a file kind that is not allowed (.${ext})`);
    }
  }
  return out;
}
