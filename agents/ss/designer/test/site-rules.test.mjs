// The Designer's example bundle against the site checker's strict allow-list (P3-T05).
// The real checker is crates/ss-sitecheck (P3-T04, branch p3/t04-sitecheck, files
// src/checks/html.rs, urls.rs, files.rs; rulings R59, R61, R71, R73, R74). The rules are
// mirrored here in pure JS (../lib/site-rules.mjs) so the example and the prompt rules
// are tested without a Rust build. A later sweep makes this test import the checker's
// exact attribute table once P3-T04 exports it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  CSS_AT_RULES,
  CSS_PROPERTIES,
  MAX_DEPTH,
  MAX_ELEMENTS,
  checkBundle,
  checkCss,
} from "../lib/site-rules.mjs";

const PACK = fileURLToPath(new URL("..", import.meta.url));
const GOOD = join(PACK, "examples/good-bundle");
const input = JSON.parse(
  readFileSync(join(PACK, "examples/good-bundle.job-input.json"), "utf8"),
);
const FACTS = {
  name: input.facts.name,
  phone: input.facts.phone,
  whatsapp: input.facts.whatsapp,
};

function load(dir = GOOD, prefix = "", map = new Map()) {
  for (const e of readdirSync(join(dir, prefix), { withFileTypes: true })) {
    const p = prefix ? `${prefix}/${e.name}` : e.name;
    if (e.isDirectory()) load(dir, p, map);
    else map.set(p, readFileSync(join(dir, p)));
  }
  return map;
}
const text = (map, name) => map.get(name).toString("utf8");

/** The good bundle with index.html changed by `change(html)`, and extra files added. */
function variant(change, extra = {}) {
  const map = load();
  map.set("index.html", Buffer.from(change(text(map, "index.html"))));
  for (const [k, v] of Object.entries(extra)) map.set(k, Buffer.from(v));
  return map;
}
const findings = (map) => checkBundle(map, FACTS);
const refuses = (map, re, why) => {
  const f = findings(map);
  assert.ok(
    f.some((x) => re.test(x)),
    `${why}: expected a finding like ${re}, got ${JSON.stringify(f)}`,
  );
};
// put markup into the page body, before the Call and WhatsApp bar
const inBody = (markup) => (html) =>
  html.replace("</main>", `${markup}\n</main>`);

test("the good bundle passes the strict allow-list", () => {
  assert.deepEqual(findings(load()), []);
});

test("the good bundle has no JavaScript and no .json but the root manifest.json", () => {
  const files = [...load().keys()];
  assert.ok(!files.some((f) => /\.(m|c)?js$/.test(f)));
  assert.deepEqual(
    files.filter((f) => f.endsWith(".json")),
    ["manifest.json"],
  );
  const pages = files.filter((f) => f.endsWith(".html"));
  assert.equal(pages.length, 4);
  for (const p of pages) {
    const html = text(load(), p);
    assert.ok(
      !/<script|\son[a-z]+=|javascript:|data:/i.test(html),
      `${p} has no script, on* or data url`,
    );
  }
});

test("files: no .js, no .json but the root manifest.json, no odd kinds", () => {
  refuses(
    variant((h) => h, { "assets/app.js": "x" }),
    /no JavaScript/,
    "a .js file",
  );
  refuses(
    variant((h) => h, { "assets/data.json": "{}" }),
    /no \.json file except/,
    "a nested .json",
  );
  refuses(
    variant((h) => h, { "other.json": "{}" }),
    /no \.json file except/,
    "a second root .json",
  );
  refuses(
    variant((h) => h, { "assets/x.svg": "<svg></svg>" }),
    /not allowed \(\.svg\)/,
    "an svg file",
  );
});

test("html: no script element, no on* attribute, no javascript: or data: url", () => {
  refuses(
    variant(inBody("<script>1</script>")),
    /<script> is not allowed/,
    "script",
  );
  refuses(
    variant(inBody('<p onclick="x()">a</p>')),
    /onclick attribute is not allowed/,
    "on*",
  );
  refuses(
    variant(inBody('<a href="javascript:alert(1)">x</a>')),
    /script or data url|derived from the business facts/,
    "javascript:",
  );
  refuses(
    variant(inBody('<img src="data:image/png;base64,AAAA" alt="x">')),
    /local file|script or data/,
    "data:",
  );
});

test("html: explicit, closed html, head and body, one doctype", () => {
  refuses(
    variant((h) => h.replace("<!doctype html>", "")),
    /must start with <!doctype html>/,
    "doctype",
  );
  refuses(
    variant((h) => h.replace("<body>", "")),
    /exactly one explicit <body>|does not close/,
    "no body",
  );
  refuses(
    variant((h) => h.replace("</body>\n", "")),
    /does not close|never closed/,
    "body not closed",
  );
  refuses(
    variant((h) => h.replace("<head>", "")),
    /exactly one explicit <head>|does not close|must be inside/,
    "no head",
  );
  refuses(
    variant(inBody("<p>open")),
    /does not close the open <p>|never closed/,
    "unclosed p",
  );
  refuses(
    variant(inBody("<br></br>")),
    /has no content/,
    "end tag of a void element",
  );
  refuses(variant(inBody("<!-- note -->")), /comments/, "comment");
  refuses(variant(inBody("<![CDATA[x]]>")), /comments, CDATA/, "cdata");
});

test("html: local resources only", () => {
  refuses(
    variant(inBody('<img src="https://example.test/a.png" alt="x">')),
    /local file/,
    "remote img",
  );
  refuses(
    variant(inBody('<img src="//example.test/a.png" alt="x">')),
    /local file/,
    "protocol relative img",
  );
  refuses(
    variant(inBody('<img src="assets/missing.png" alt="x">')),
    /not in the bundle/,
    "missing img",
  );
  refuses(
    variant(inBody('<img src="assets\\1.png" alt="x">')),
    /backslash/,
    "backslash path",
  );
  refuses(
    variant(inBody('<img srcset="https://example.test/a.png 2x" alt="x">')),
    /local file/,
    "remote srcset",
  );
  refuses(
    variant(
      inBody('<img src="assets/1.png" alt="x" ping="https://example.test">'),
    ),
    /ping attribute is not allowed/,
    "ping",
  );
});

test("html: the viewport is exactly width=device-width, initial-scale=1", () => {
  refuses(
    variant((h) =>
      h.replace("width=device-width, initial-scale=1", "width=device-width"),
    ),
    /viewport/,
    "short viewport",
  );
  refuses(
    variant((h) =>
      h.replace(
        "width=device-width, initial-scale=1",
        "width=device-width, initial-scale=1, maximum-scale=1",
      ),
    ),
    /viewport/,
    "extra viewport words",
  );
  refuses(
    variant((h) => h.replace(/<meta name="viewport"[^>]*>\n/, "")),
    /viewport/,
    "no viewport",
  );
  refuses(
    variant((h) =>
      h.replace(
        "<title>",
        '<meta name="viewport" content="width=device-width, initial-scale=1">\n<title>',
      ),
    ),
    /viewport/,
    "two viewports",
  );
});

test("html: the business name is in the title and in a visible h1", () => {
  refuses(
    variant((h) => h.replace(/<title>[^<]*<\/title>/, "<title>Home</title>")),
    /not in <title>/,
    "title",
  );
  refuses(
    variant((h) => h.replace("<h1>Zodwa Hair Studio</h1>", "<h1>Welcome</h1>")),
    /not in a visible <h1>/,
    "h1",
  );
  refuses(
    variant((h) => h.replace("<h1>", "<h1 hidden>")),
    /not in a visible <h1>/,
    "hidden h1",
  );
  refuses(
    variant((h) => h.replace("<h1>", '<h1 style="display:none">')),
    /not in a visible <h1>/,
    "display none h1",
  );
});

test("html: charset first in head, link rel and http-equiv limited", () => {
  refuses(
    variant((h) => h.replace('<meta charset="utf-8">\n', "")),
    /charset/,
    "no charset",
  );
  refuses(
    variant((h) =>
      h.replace(
        '<meta charset="utf-8">\n<meta name="viewport" content="width=device-width, initial-scale=1">',
        '<meta name="viewport" content="width=device-width, initial-scale=1">\n<meta charset="utf-8">',
      ),
    ),
    /charset/,
    "charset not first",
  );
  refuses(
    variant((h) => h.replace('charset="utf-8"', 'charset="latin1"')),
    /charset/,
    "other charset",
  );
  refuses(
    variant((h) =>
      h.replace("<title>", '<link rel="preload" href="assets/1.png">\n<title>'),
    ),
    /rel must be exactly/,
    "link rel preload",
  );
  refuses(
    variant((h) =>
      h.replace(
        "<title>",
        '<link rel="stylesheet" href="https://example.test/a.css">\n<title>',
      ),
    ),
    /local file/,
    "remote stylesheet",
  );
  refuses(
    variant((h) =>
      h.replace(
        "<title>",
        '<meta http-equiv="refresh" content="0; url=index.html">\n<title>',
      ),
    ),
    /http-equiv/,
    "refresh",
  );
  assert.deepEqual(
    findings(
      variant((h) =>
        h.replace(
          "<title>",
          '<meta http-equiv="Content-Type" content="text/html; charset=utf-8">\n<title>',
        ),
      ),
    ),
    [],
    "a content-type utf-8 meta is allowed",
  );
  assert.deepEqual(
    findings(
      variant(
        (h) =>
          h.replace(
            "<title>",
            '<link rel="stylesheet" href="assets/site.css">\n<title>',
          ),
        { "assets/site.css": "body{margin:0}" },
      ),
    ),
    [],
    "a local stylesheet is allowed",
  );
});

test("css: no backslash, no @import, no // anywhere (R71), url() and image-set() local only", () => {
  const css = (s) =>
    checkCss(s, {
      label: "css",
      resource: (raw) =>
        raw.startsWith("assets/") ? [] : [`not local: ${raw}`],
    });
  assert.deepEqual(css("body{margin:0;background:url(assets/1.png)}"), []);
  assert.deepEqual(css('body{background:image-set("assets/1.png" 1x)}'), []);
  assert.ok(css("a{content:'\\41'}").some((f) => /backslash/.test(f)));
  assert.ok(css("@import url(a.css);").some((f) => /@import/.test(f)));
  assert.ok(css("@IMPORT 'a.css';").some((f) => /@import/.test(f)));
  assert.ok(css("body{margin:0}// note").some((f) => /\/\//.test(f)));
  assert.ok(
    css("/* see https://example.test */body{margin:0}").some((f) =>
      /\/\//.test(f),
    ),
  );
  assert.ok(css("/* // */body{margin:0}").some((f) => /\/\//.test(f)));
  assert.ok(css("body{background:url(//example.test/a.png)}").length > 0);
  assert.ok(css("body{background:url(https://example.test/a.png)}").length > 0);
  assert.ok(css("body{background:url(data:image/png;base64,AAAA)}").length > 0);
  assert.ok(
    css('body{background:image-set("https://example.test/a.png" 1x)}').length >
      0,
  );
  assert.ok(
    css("body{background:src('https://example.test/a.png')}").length > 0,
  );
  assert.ok(css("a{content:'a:b'}").some((f) => /colon/.test(f)));
  // in the real page: a style element and a style attribute
  refuses(
    variant((h) => h.replace("</style>", "/* // */</style>")),
    /\/\//,
    "// in a style element",
  );
  refuses(
    variant(
      inBody('<p style="background:url(https://example.test/a.png)">x</p>'),
    ),
    /plain local path/,
    "remote url in a style attribute",
  );
  refuses(
    variant(
      (h) =>
        h.replace(
          "<title>",
          '<link rel="stylesheet" href="assets/site.css">\n<title>',
        ),
      { "assets/site.css": "@import 'x.css';" },
    ),
    /@import/,
    "css file",
  );
});

test("html: only allow-listed attributes (R74)", () => {
  const ok = [
    '<p id="a" class="b" style="margin:0" lang="en" dir="ltr" title="t" tabindex="0" role="note" aria-label="x" data-x="1">x</p>',
    '<img src="assets/1.png" srcset="assets/1.png 1x, assets/2.png 2x" sizes="100vw" alt="x" width="8" height="8" loading="lazy" decoding="async">',
    "<p hidden>x</p>",
  ];
  for (const m of ok) assert.deepEqual(findings(variant(inBody(m))), [], m);
  const bad = [
    ['<a href="contact.html" ping="x">x</a>', /ping/],
    ['<a href="contact.html" download>x</a>', /download/],
    ['<a href="contact.html" target="_blank">x</a>', /target/],
    ['<p contenteditable="true">x</p>', /contenteditable/],
    ['<p accesskey="a">x</p>', /accesskey/],
    ['<img src="assets/1.png" alt="x" srcdoc="a">', /srcdoc/],
    ['<p formaction="x">x</p>', /formaction/],
    ['<p onmouseover="x">x</p>', /onmouseover/],
    ['<p xmlns:xlink="x">x</p>', /xmlns:xlink/],
  ];
  for (const [m, re] of bad) refuses(variant(inBody(m)), re, m);
});

test("html: svg has a short element list, no use element, no links (R73)", () => {
  const svg =
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8" width="8" height="8" role="img" aria-label="x"><defs><linearGradient id="g" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#fff" stop-opacity="1"></stop></linearGradient></defs><g fill="none" stroke="#000" stroke-width="1" stroke-linecap="round"><path d="M0 0L8 8"></path><circle cx="4" cy="4" r="2"></circle><rect x="1" y="1" width="2" height="2" rx="1"></rect></g></svg>';
  assert.deepEqual(findings(variant(inBody(svg))), []);
  refuses(
    variant(
      inBody(
        '<svg viewBox="0 0 8 8"><symbol id="s"></symbol><use href="#s"></use></svg>',
      ),
    ),
    /<use> is not allowed inside svg/,
    "svg use",
  );
  refuses(
    variant(inBody('<svg viewBox="0 0 8 8"><use></use></svg>')),
    /<use> is not allowed inside svg/,
    "svg use, no href",
  );
  refuses(
    variant(inBody('<svg viewBox="0 0 8 8"><script></script></svg>')),
    /<script>/,
    "svg script",
  );
  refuses(
    variant(
      inBody(
        '<svg viewBox="0 0 8 8"><image href="assets/1.png"></image></svg>',
      ),
    ),
    /<image> is not allowed inside svg/,
    "svg image",
  );
  refuses(
    variant(inBody('<svg viewBox="0 0 8 8"><a href="x"></a></svg>')),
    /<a> is not allowed inside svg/,
    "svg a",
  );
  refuses(
    variant(
      inBody('<svg viewBox="0 0 8 8"><path d="M0 0" onload="x"></path></svg>'),
    ),
    /onload/,
    "svg on*",
  );
  refuses(
    variant(
      inBody('<svg viewBox="0 0 8 8"><path d="M0 0" href="x"></path></svg>'),
    ),
    /href attribute is not allowed/,
    "svg href",
  );
});

test("html: at most 10,000 elements and 64 levels per page (R73)", () => {
  const deep = (n) => "<div>".repeat(n) + "x" + "</div>".repeat(n);
  // the good page has 1 + 1 + ... elements; stay inside the nesting limit with the shell (html, body, main = 3)
  assert.deepEqual(findings(variant(inBody(deep(MAX_DEPTH - 4)))), []);
  refuses(variant(inBody(deep(MAX_DEPTH))), /nested more than 64/, "depth");
  const many = (n) => "<span></span>".repeat(n);
  refuses(
    variant(inBody(many(MAX_ELEMENTS))),
    /more than 10000 elements/,
    "element count",
  );
  assert.deepEqual(findings(variant(inBody(many(1000)))), []);
});

test("html: external links only as derived from the facts; wa.me text only the canonical greeting", () => {
  const ok = [
    '<a href="tel:+27825550142">x</a>',
    '<a href="https://wa.me/27825550142">x</a>',
    '<a href="https://wa.me/27825550142?text=Hi%20Zodwa%20Hair%20Studio">x</a>',
    '<a href="prices.html">x</a>',
    '<a href="#top">x</a>',
  ];
  for (const m of ok) assert.deepEqual(findings(variant(inBody(m))), [], m);
  const bad = [
    '<a href="https://example.test/">x</a>',
    '<a href="tel:+27825550199">x</a>',
    '<a href="https://wa.me/27825550199">x</a>',
    '<a href="https://wa.me/27825550142?text=Hello">x</a>',
    '<a href="https://wa.me/27825550142?text=Hi+Zodwa+Hair+Studio">x</a>',
    '<a href="https://wa.me/27825550142?text=hi%20zodwa%20hair%20studio">x</a>',
    '<a href="https://wa.me/27825550142?text=Hi%20Zodwa%20Hair%20Studio&amp;x=1">x</a>',
    '<a href="mailto:a@example.test">x</a>',
    '<a href="javascript:void(0)">x</a>',
    '<a href="missing.html">x</a>',
  ];
  for (const m of bad)
    refuses(
      variant(inBody(m)),
      /derived from the business facts|not in the bundle|script or data/,
      m,
    );
});

test("html: placeholder text, em-dashes and images without alt are refused", () => {
  refuses(
    variant(inBody("<p>[COMPANY NAME]</p>")),
    /placeholder/,
    "bracket placeholder",
  );
  refuses(variant(inBody("<p>Lorem ipsum dolor</p>")), /placeholder/, "lorem");
  refuses(variant(inBody("<p>{{ phone }}</p>")), /placeholder/, "mustache");
  refuses(
    variant(inBody(`<p>a ${String.fromCodePoint(0x2014)} b</p>`)),
    /em-dash/,
    "em-dash",
  );
  refuses(
    variant(inBody('<img src="assets/1.png">')),
    /without an alt/,
    "no alt",
  );
});

test("text: a control character or a byte order mark is refused", () => {
  refuses(
    variant((h) => h.replace("<main>", `<main>${String.fromCodePoint(1)}`)),
    /control character U\+0001/,
    "control",
  );
  refuses(
    variant((h) => `﻿${h}`),
    /byte order mark/,
    "bom",
  );
});

test("the Designer prompt says each of these rules in plain words", () => {
  const prompts = [
    "job-build-preview.md",
    "job-change-preview.md",
    "bundle-contract.md",
  ].map((f) => [f, readFileSync(join(PACK, f), "utf8")]);
  const needles = [
    "no script elements",
    "no `.js` files",
    "on* attributes",
    "No `.json` file except the root `manifest.json`",
    "Close every HTML element",
    "svg may self-close",
    "no `video`, `audio`, `source`, `track` or `area`",
    "no JavaScript at all",
    "no comments at all",
    "printable ASCII",
    "plain local path",
    "at most 200 `url(#...)` references",
    "at most 2,000 svg elements",
    "`.css` file",
    "and `@font-face`",
    "at most 4 layers",
    "`backdrop-filter`",
    "`mix-blend-mode`",
    "`background-blend-mode`",
    "`column-gap`: use `gap`",
    "`will-change`",
    "`content-visibility`",
    "No `href` and no `xlink:href` on any svg element",
    "200 children",
    "<!doctype html>",
    "explicit `html`, `head` and `body`",
    "`data:`",
    "`javascript:`",
    "`width=device-width, initial-scale=1`",
    "business name in the title and in a visible `h1`",
    "no backslash",
    "`@import`",
    "no `//` anywhere in CSS, comments included",
    "`url()`",
    "`image-set()`",
    "stylesheet, icon or apple-touch-icon",
    "content-type",
    "canonical",
    "Hi <business name>",
    "no svg `use` element",
    "10,000 elements",
    "nested deeper than 64",
    "`ping`",
  ];
  const [, build] = prompts[0];
  const [, change] = prompts[1];
  const [, contract] = prompts[2];
  for (const n of needles) {
    assert.ok(
      build.includes(n) || contract.includes(n),
      `build prompt or contract says: ${n}`,
    );
    assert.ok(
      change.includes(n) || contract.includes(n),
      `change prompt or contract says: ${n}`,
    );
  }
  for (const [f, t] of [prompts[0], prompts[1]]) {
    assert.ok(
      t.includes("./pack/bundle-contract.md"),
      `${f} points at the contract`,
    );
    assert.ok(
      t.includes("Site checker rules"),
      `${f} names the site checker rules`,
    );
  }
  for (const word of [
    "id",
    "class",
    "style",
    "lang",
    "dir",
    "title",
    "hidden",
    "tabindex",
    "role",
    "aria-*",
    "data-*",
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
  ]) {
    assert.ok(
      contract.includes(`\`${word}\``),
      `the attribute list names ${word}`,
    );
  }
});

test("html: images only, svg may self-close, svg url() is a local #id", () => {
  for (const m of [
    '<video src="assets/1.png"></video>',
    '<audio src="assets/1.png"></audio>',
    '<picture><source srcset="assets/1.png"></picture>',
    '<map name="m"><area href="contact.html"></map>',
  ]) {
    refuses(variant(inBody(m)), /is not allowed/, m);
  }
  const good =
    '<svg viewBox="0 0 8 8"><defs><linearGradient id="g"></linearGradient></defs><path d="M0 0" fill="url(#g)"/><rect x="1" y="1" width="2" height="2" clip-path="url(#g)"/></svg>';
  assert.deepEqual(findings(variant(inBody(good))), []);
  for (const attr of ["fill", "stroke", "clip-path", "mask", "stop-color"]) {
    refuses(
      variant(
        inBody(
          `<svg viewBox="0 0 8 8"><path d="M0 0" ${attr}="url(assets/1.png)"/></svg>`,
        ),
      ),
      /must point at a local #id/,
      attr,
    );
    refuses(
      variant(
        inBody(
          `<svg viewBox="0 0 8 8"><path d="M0 0" ${attr}="url(https://example.test/a.svg#x)"/></svg>`,
        ),
      ),
      /must point at a local #id/,
      attr,
    );
  }
  // an html element may not self-close
  refuses(
    variant(inBody("<div/>")),
    /not allowed, close the element/,
    "html self-close",
  );
});

test("html: the only charset declarations are meta charset first and an optional content-type utf-8", () => {
  const withCt = variant((h) =>
    h.replace(
      "<title>",
      '<meta http-equiv="content-type" content="text/html; charset=utf-8">\n<title>',
    ),
  );
  assert.deepEqual(findings(withCt), []);
  refuses(
    variant((h) =>
      h.replace(
        "<title>",
        '<meta http-equiv="content-type" content="text/html; charset=iso-8859-1">\n<title>',
      ),
    ),
    /http-equiv/,
    "content-type naming another charset",
  );
  refuses(
    variant((h) => h.replace("<title>", '<meta charset="utf-8">\n<title>')),
    /charset/,
    "a second meta charset",
  );
});

test("the contract and instructions say no JavaScript at all, and the example lint is not the gate (R76)", () => {
  for (const f of ["bundle-contract.md", "instructions.md"]) {
    const doc = readFileSync(join(PACK, f), "utf8");
    assert.ok(
      !/inline script is allowed/i.test(doc),
      `${f}: no inline script allowance`,
    );
    assert.ok(
      !/no scripts from other sites/i.test(doc),
      `${f}: no softer script rule`,
    );
    assert.ok(
      doc.includes("no JavaScript at all") ||
        doc.includes("There is no JavaScript at all"),
      `${f}: says no JavaScript at all`,
    );
  }
  const contract = readFileSync(join(PACK, "bundle-contract.md"), "utf8");
  assert.ok(
    contract.includes(
      "only a lint for the example bundle, not a second checker (R76)",
    ),
  );
  assert.ok(contract.includes("ss-sitecheck"));
  assert.match(
    readFileSync(join(PACK, "lib/site-rules.mjs"), "utf8").slice(0, 400),
    /R76: the real gate is the Rust site checker/,
  );
});

test("css (R83): no comment, no tab or invisible character, url() only plain local paths", () => {
  const css = (s) =>
    checkCss(s, {
      label: "css",
      resource: (raw) =>
        raw.startsWith("assets/") ? [] : [`not local: ${raw}`],
    });
  assert.deepEqual(css("body{margin:0}\na{color:#fff}"), []);
  assert.deepEqual(
    css('body{background:url("assets/1.png");font-family:"Arial"}'),
    [],
  );
  const bad = [
    ["/* note */body{margin:0}", /comment/],
    ["body{margin:0}/**/", /comment/],
    ["body{/* a */margin:0}", /comment/],
    ["body{\tmargin:0}", /printable ascii/],
    ["body{margin:0}\r\n", /printable ascii/],
    [`body{margin:0${String.fromCodePoint(0x200b)}}`, /printable ascii/],
    [`body{margin:0${String.fromCodePoint(0xa0)}}`, /printable ascii/],
    [`a{content:"caf${String.fromCodePoint(0xe9)}"}`, /printable ascii/],
    ["a{content:'\\41'}", /backslash/],
    ["a{content:'a//b'}", /\/\//],
    ["body{background:url(assets/1.png?x=1)}", /plain local path/],
    ["body{background:url(assets/1.png#a)}", /plain local path/],
    ["body{background:url(#a)}", /plain local path/],
    ["body{background:url(assets/a b.png)}", /plain local path|not local/],
    ['body{background:url("assets/a:b.png")}', /plain local path|colon/],
    ['body{background:image-set("assets/1.png?x" 1x)}', /plain local path/],
    [
      'body{background:image-set("https://example.test/a.png" 1x)}',
      /plain local path/,
    ],
    ["body{background:src(assets/1.png?x)}", /plain local path/],
  ];
  for (const [s, re] of bad) {
    assert.ok(
      css(s).some((x) => re.test(x)),
      `${JSON.stringify(s)} -> ${JSON.stringify(css(s))}`,
    );
  }
  // in a real page too: a style element and a style attribute
  refuses(
    variant((h) => h.replace("</style>", "/* x */</style>")),
    /comment/,
    "comment in the style element",
  );
  refuses(
    variant((h) => h.replace("</style>", "\tp{margin:0}</style>")),
    /printable ascii/,
    "tab in the style element",
  );
  refuses(
    variant(inBody('<p style="margin:0 /* x */">x</p>')),
    /comment/,
    "comment in a style attribute",
  );
  refuses(
    variant(inBody('<p style="background:url(assets/1.png?x=1)">x</p>')),
    /plain local path/,
    "query in a style attribute url",
  );
  refuses(
    variant(
      (h) =>
        h.replace(
          "<title>",
          '<link rel="stylesheet" href="assets/site.css">\n<title>',
        ),
      { "assets/site.css": "/* note */body{margin:0}" },
    ),
    /comment/,
    "comment in a css file",
  );
  refuses(
    variant(
      (h) =>
        h.replace(
          "<title>",
          '<link rel="stylesheet" href="assets/site.css">\n<title>',
        ),
      { "assets/site.css": "body{\tmargin:0}" },
    ),
    /printable ascii/,
    "tab in a css file",
  );
});

test("svg (R83): at most 200 url(#...) references per page and 200 children in a mask or clipPath", () => {
  const refs = (n) =>
    `<svg viewBox="0 0 8 8"><defs><linearGradient id="g"></linearGradient></defs>${'<path d="M0 0" fill="url(#g)"/>'.repeat(n)}</svg>`;
  assert.deepEqual(findings(variant(inBody(refs(200)))), []);
  refuses(variant(inBody(refs(201))), /more than 200 url\(#/, "201 references");
  const kids = (tag, n) =>
    `<svg viewBox="0 0 8 8"><${tag} id="m">${'<rect x="1" y="1" width="2" height="2"/>'.repeat(n)}</${tag}></svg>`;
  for (const tag of ["clipPath", "mask"]) {
    assert.deepEqual(findings(variant(inBody(kids(tag, 200)))), [], tag);
    refuses(variant(inBody(kids(tag, 201))), /more than 200 children/, tag);
  }
});

test("css (R87): only the listed properties and at-rules, shadows at most 4 layers with no var()", () => {
  const css = (s) => checkCss(s, { label: "css", resource: () => [] });
  // the example css and ordinary Designer css pass
  for (const ok of [
    "body{margin:0;font-family:system-ui,sans-serif;color:#2a2a30;background:#fff7fa}",
    ".grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(140px,1fr));gap:8px}",
    "a:hover{text-decoration:underline}\n@media (min-width:600px){main{max-width:640px}}",
    "@keyframes spin{from{transform:rotate(0)}to{transform:rotate(360deg)}}",
    "@font-face{font-family:X;src:url(assets/x.woff2);font-display:swap}",
    ":root{--accent:#d63384}a{color:var(--accent)}",
    "a{box-shadow:0 1px 2px #000,0 2px 4px #000,0 4px 8px #000,0 8px 16px #000}",
    "a{text-shadow:0 0 1px #000,0 0 2px #000,0 0 3px #000,0 0 4px #000}",
    "a{box-shadow:0 1px rgba(0,0,0,.2),0 2px rgba(0,0,0,.2)}",
  ]) {
    assert.deepEqual(css(ok), [], ok);
  }
  // the properties the Designer must never use
  for (const p of [
    "filter:blur(1px)",
    "backdrop-filter:blur(2px)",
    "mix-blend-mode:multiply",
    "background-blend-mode:multiply",
    "clip-path:circle(50%)",
    "mask:url(assets/1.png)",
    "mask-image:linear-gradient(#000,#fff)",
    "-webkit-mask-image:linear-gradient(#000,#fff)",
    "columns:2",
    "column-count:2",
    "column-gap:8px",
    "perspective:100px",
    "will-change:transform",
    "contain:layout",
    "container-type:inline-size",
    "content-visibility:auto",
    "all:unset",
    "-webkit-filter:blur(1px)",
    "made-up:1",
  ]) {
    const found = css(`a{${p}}`);
    assert.ok(
      found.some((x) => /is not allowed/.test(x)),
      `${p}: ${JSON.stringify(found)}`,
    );
    // inside a media block, after another declaration, and in a style attribute
    assert.ok(
      css(`@media (min-width:1px){a{margin:0;${p}}}`).some((x) =>
        /is not allowed/.test(x),
      ),
      `media ${p}`,
    );
    refuses(
      variant(inBody(`<p style="${p}">x</p>`)),
      /css property .* is not allowed/,
      `attribute ${p}`,
    );
  }
  // a semicolon inside a string cannot hide a property
  assert.ok(
    css('a{content:"x;filter:blur(1px)"}').some((x) =>
      /filter is not allowed/.test(x),
    ),
  );
  // at-rules
  for (const at of [
    "@import url(a.css);",
    "@supports (display:grid){a{margin:0}}",
    "@container (min-width:1px){a{margin:0}}",
    "@layer x{a{margin:0}}",
    "@page{margin:0}",
    "@namespace x;",
    "@property --x{syntax:'*'}",
  ]) {
    assert.ok(
      css(at).some((x) => /at-rule|@import/.test(x)),
      at,
    );
  }
  assert.deepEqual([...CSS_AT_RULES].sort(), [
    "-webkit-keyframes",
    "font-face",
    "keyframes",
    "media",
  ]);
  // shadows
  const five =
    "a{box-shadow:0 1px #000,0 2px #000,0 3px #000,0 4px #000,0 5px #000}";
  assert.ok(css(five).some((x) => /more than 4 layers/.test(x)));
  assert.ok(
    css(five.replace("box-shadow", "text-shadow")).some((x) =>
      /more than 4 layers/.test(x),
    ),
  );
  assert.ok(css("a{box-shadow:0 1px var(--c)}").some((x) => /var\(\)/.test(x)));
  assert.ok(css("a{text-shadow:var(--s)}").some((x) => /var\(\)/.test(x)));
  // in a .css file too
  refuses(
    variant(
      (h) =>
        h.replace(
          "<title>",
          '<link rel="stylesheet" href="assets/site.css">\n<title>',
        ),
      { "assets/site.css": "a{filter:blur(1px)}" },
    ),
    /filter is not allowed/,
    "css file",
  );
  refuses(
    variant((h) => h.replace("</style>", "a{column-gap:8px}</style>")),
    /column-gap is not allowed/,
    "style element",
  );
});

test("the contract lists every allowed css property and names the forbidden ones (R87)", () => {
  const contract = readFileSync(join(PACK, "bundle-contract.md"), "utf8");
  for (const p of CSS_PROPERTIES)
    assert.ok(contract.includes(`\`${p}\``), `the contract lists ${p}`);
  assert.equal(
    CSS_PROPERTIES.size,
    208,
    "the same 208 names as ss_sitecheck allow::CSS_PROPERTIES",
  );
  for (const never of [
    "column-gap",
    "filter",
    "backdrop-filter",
    "mix-blend-mode",
    "background-blend-mode",
    "clip-path",
    "mask",
    "columns",
    "perspective",
    "will-change",
    "contain",
    "content-visibility",
    "all",
  ]) {
    assert.ok(!CSS_PROPERTIES.has(never), `${never} is not allowed`);
  }
  for (const f of ["job-build-preview.md", "job-change-preview.md"]) {
    const t = readFileSync(join(PACK, f), "utf8");
    for (const n of [
      "filter",
      "backdrop-filter",
      "mix-blend-mode",
      "background-blend-mode",
      "clip-path",
      "mask",
      "columns",
      "column-*",
      "perspective",
      "will-change",
      "contain",
      "container queries",
      "content-visibility",
      "all",
      "at most 4 layers",
      "2,000 svg elements",
      ".css",
    ]) {
      assert.ok(t.includes(n), `${f} says ${n}`);
    }
  }
});

test("svg (R87): the limits are summed over the whole page; no href on svg elements; stylesheet links only to .css", () => {
  const svgRefs = (n) =>
    `<svg viewBox="0 0 8 8">${'<path d="M0 0" fill="url(#g)"/>'.repeat(n)}</svg>`;
  assert.deepEqual(findings(variant(inBody(svgRefs(100) + svgRefs(100)))), []);
  refuses(
    variant(inBody(svgRefs(101) + svgRefs(100))),
    /more than 200 url\(#/,
    "101 + 100 references",
  );
  const kids = (n) =>
    `<svg viewBox="0 0 8 8"><mask id="m">${'<rect x="1" y="1" width="2" height="2"/>'.repeat(n)}</mask></svg>`;
  const clip = (n) => kids(n).replace(/mask/g, "clipPath");
  assert.deepEqual(findings(variant(inBody(kids(100) + clip(100)))), []);
  refuses(
    variant(inBody(kids(101) + clip(100))),
    /more than 200 children/,
    "101 + 100 container children",
  );
  const els = (n) =>
    `<svg viewBox="0 0 8 8"><g>${"<g></g>".repeat(n)}</g></svg>`;
  assert.deepEqual(findings(variant(inBody(els(998) + els(998)))), []);
  refuses(
    variant(inBody(els(998) + els(999))),
    /more than 2000 svg elements/,
    "2,001 svg elements over two svgs",
  );
  assert.deepEqual(findings(variant(inBody(els(1998)))), []);
  refuses(
    variant(inBody(els(1999))),
    /more than 2000 svg elements/,
    "2,001 svg elements in one svg",
  );
  for (const el of [
    "path",
    "rect",
    "circle",
    "g",
    "stop",
    "linearGradient",
    "symbol",
  ]) {
    for (const a of ["href", "xlink:href"]) {
      refuses(
        variant(
          inBody(`<svg viewBox="0 0 8 8"><${el} ${a}="#x"></${el}></svg>`),
        ),
        /attribute is not allowed/,
        `${a} on ${el}`,
      );
    }
  }
  const sheet = (href, extra) =>
    variant(
      (h) =>
        h.replace("<title>", `<link rel="stylesheet" href="${href}">\n<title>`),
      extra,
    );
  assert.deepEqual(
    findings(sheet("assets/site.css", { "assets/site.css": "body{margin:0}" })),
    [],
  );
  assert.deepEqual(
    findings(sheet("assets/site.CSS", { "assets/site.CSS": "body{margin:0}" })),
    [],
  );
  for (const href of [
    "assets/notes.txt",
    "assets/site.css.txt",
    "assets/1.png",
    "assets/site.css.png",
    "index.html",
  ]) {
    refuses(
      sheet(href, {
        "assets/notes.txt": "x",
        "assets/site.css.txt": "x",
        "assets/site.css.png": "x",
      }),
      /must point at a \.css file/,
      href,
    );
  }
  // an icon link is not a stylesheet link
  assert.deepEqual(
    findings(
      variant((h) =>
        h.replace("<title>", '<link rel="icon" href="assets/1.png">\n<title>'),
      ),
    ),
    [],
  );
});
