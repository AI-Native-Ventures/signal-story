// The Designer's example bundle against the site checker's strict allow-list (P3-T05).
// The real checker is crates/ss-sitecheck (P3-T04, branch p3/t04-sitecheck, files
// src/checks/html.rs, urls.rs, files.rs; rulings R59, R61, R71, R73, R74). The rules are
// mirrored here in pure JS (../lib/site-rules.mjs) so the example and the prompt rules
// are tested without a Rust build. A later sweep makes this test import the checker's
// exact attribute table once P3-T04 exports it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  CSS_AT_RULES,
  CSS_PROPERTIES,
  MAX_DEPTH,
  MAX_ELEMENTS,
  checkBundle,
  checkCss,
} from "../lib/site-rules.mjs";
import { newCssStats } from "../lib/css-rules.mjs";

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

test("html: at most 5,000 elements and 64 levels per page (R73, R90b)", () => {
  const deep = (n) => "<div>".repeat(n) + "x" + "</div>".repeat(n);
  // the good page has 1 + 1 + ... elements; stay inside the nesting limit with the shell (html, body, main = 3)
  assert.deepEqual(findings(variant(inBody(deep(MAX_DEPTH - 4)))), []);
  refuses(variant(inBody(deep(MAX_DEPTH))), /nested more than 64/, "depth");
  const many = (n) => "<span></span>".repeat(n);
  refuses(
    variant(inBody(many(MAX_ELEMENTS))),
    /more than 5000 elements/,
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
    "`column-gap`",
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
    "5,000 elements",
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
      /exactly url\(#id\)/,
      attr,
    );
    refuses(
      variant(
        inBody(
          `<svg viewBox="0 0 8 8"><path d="M0 0" ${attr}="url(https://example.test/a.svg#x)"/></svg>`,
        ),
      ),
      /exactly url\(#id\)/,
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
    ".grid{display:grid;column-gap:8px;row-gap:4px}",
    "p{-webkit-line-clamp:3;text-wrap:balance;font-variant-numeric:tabular-nums;inline-size:10px}",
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
    "column-width:100px",
    "column-rule:1px solid #000",
    "stroke-dasharray:4",
    "stroke-dashoffset:2",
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
    variant((h) => h.replace("</style>", "a{column-count:2}</style>")),
    /column-count is not allowed/,
    "style element",
  );
});

test("the contract lists every allowed css property and names the forbidden ones (R87)", () => {
  const contract = readFileSync(join(PACK, "bundle-contract.md"), "utf8");
  for (const p of CSS_PROPERTIES)
    assert.ok(contract.includes(`\`${p}\``), `the contract lists ${p}`);
  for (const never of [
    "column-count",
    "column-width",
    "stroke-dasharray",
    "stroke-dashoffset",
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

// ---------------------------------------------------------------------------
// R90b, R93, R94: the render budget of the site checker at 526897f.

const sheetOf =
  (...hrefs) =>
  (h) =>
    h.replace(
      "<title>",
      `${hrefs.map((x) => `<link rel="stylesheet" href="${x}">`).join("\n")}\n<title>`,
    );
const cssStyle = (css) => (h) => h.replace("</style>", `${css}</style>`);
const cssOf = (s, stats = newCssStats()) =>
  checkCss(s, { label: "css", resource: () => [], stats });
const has = (found, re) => found.some((x) => re.test(x));

test("budget (R90b): font-family and font, names, bytes, families, @font-face, var()", () => {
  assert.deepEqual(cssOf("a{font-family:A,B,C,D,E,F,G,serif}"), []);
  assert.ok(
    has(cssOf("a{font-family:A,B,C,D,E,F,G,H,I}"), /more than 8 names/),
  );
  assert.ok(
    has(cssOf(`a{font-family:${"x".repeat(201)}}`), /longer than 200 bytes/),
  );
  assert.deepEqual(cssOf(`a{font-family:${"x".repeat(200)}}`), []);
  assert.ok(has(cssOf("a{font-family:var(--f)}"), /may not use var\(\)/));
  assert.ok(has(cssOf("a{font:12px var(--f)}"), /may not use var\(\)/));
  // the font shorthand: everything after the size and line height is the family list
  assert.ok(
    has(cssOf("a{font:bold 12px/1.5 A,B,C,D,E,F,G,H,I}"), /more than 8 names/),
  );
  assert.ok(
    has(cssOf("a{font:italic bold 12px A,B,C,D,E,F,G,H,I}"), /more than 8/),
  );
  assert.deepEqual(cssOf('a{font:12px/1.4 "Open Sans",serif}'), []);
  // distinct families per bundle: exact spelling minus the quotes
  const fam = (n, p) =>
    Array.from({ length: n }, (_, i) => `${p}${i}`).join(",");
  const stats = newCssStats();
  assert.deepEqual(cssOf(`a{font-family:${fam(8, "F")}}`, stats), []);
  assert.deepEqual(
    cssOf(`b{font-family:${fam(8, "G")}}`, stats),
    [],
    "16 distinct families",
  );
  assert.ok(
    has(cssOf("c{font-family:H}", stats), /more than 16 font families/),
  );
  const same = newCssStats();
  cssOf(
    "a{font-family:Open Sans}b{font-family:\"Open Sans\"}c{font-family:'Open Sans'}",
    same,
  );
  assert.equal(same.families.size, 1);
  const spaced = newCssStats();
  cssOf('a{font-family:"A  B"}b{font-family:"A B"}', spaced);
  assert.equal(spaced.families.size, 2);
  const free = newCssStats();
  cssOf(
    "a{font-family:serif,sans-serif,monospace,system-ui,inherit,emoji,ui-rounded}",
    free,
  );
  assert.equal(free.families.size, 0, "plain lower case generics are free");
  for (const w of ["Serif", "SERIF", '"serif"', "Sans-Serif", "'system-ui'"]) {
    const st = newCssStats();
    cssOf(`a{font-family:${w}}`, st);
    assert.equal(st.families.size, 1, `${w} counts as a family`);
  }
  // 16 @font-face rules per bundle
  const face = (i) => `@font-face{font-family:F${i};src:url(assets/f.woff2)}`;
  const faces = newCssStats();
  assert.deepEqual(
    cssOf(Array.from({ length: 16 }, (_, i) => face(i)).join("\n"), faces),
    [],
  );
  assert.ok(has(cssOf(face(16), faces), /more than 16 @font-face rules/));
});

test("budget (R90b): content is at most 64 bytes with no var() and no attr()", () => {
  assert.deepEqual(cssOf(`a::before{content:"${"x".repeat(62)}"}`), []);
  assert.ok(
    has(
      cssOf(`a::before{content:"${"x".repeat(63)}"}`),
      /longer than 64 bytes/,
    ),
  );
  assert.ok(
    has(cssOf("a::before{content:var(--c)}"), /content may not use var\(\)/),
  );
  assert.ok(
    has(cssOf("a::before{content:attr(href)}"), /content may not use attr\(\)/),
  );
  assert.ok(has(cssOf("a::before{content:ATTR(href)}"), /attr\(\)/));
});

test("budget (R90b, R93): visible text, title and attribute text count toward 100,000 bytes", () => {
  assert.deepEqual(
    findings(variant(inBody(`<p>${"x".repeat(90000)}</p>`))),
    [],
  );
  refuses(
    variant(inBody(`<p>${"x".repeat(100001)}</p>`)),
    /100000 bytes of text/,
    "text",
  );
  // white space is free
  assert.deepEqual(
    findings(
      variant(
        inBody(`<p>${"x ".repeat(40000)}</p><p>${"\n".repeat(200000)}x</p>`),
      ),
    ),
    [],
  );
  // the alt, title, aria-label, aria-description, placeholder and value attributes count
  for (const a of [
    "alt",
    "title",
    "aria-label",
    "aria-description",
    "placeholder",
    "value",
  ]) {
    const big = "y".repeat(100001);
    refuses(
      variant(inBody(`<span ${a}="${big}">z</span>`)),
      /100000 bytes of text/,
      a,
    );
  }
  refuses(
    variant((h) =>
      h.replace(
        /<title>[^<]*<\/title>/,
        `<title>Home | Zodwa Hair Studio ${"t".repeat(100001)}</title>`,
      ),
    ),
    /100000 bytes of text/,
    "title element",
  );
  // style text is not counted
  assert.deepEqual(
    findings(variant(cssStyle("a{margin:0}\n".repeat(8000)))),
    [],
  );
});

test("budget (R93): css bytes per page count each link, 1 MiB per bundle, at most 8 stylesheet links", () => {
  const rule = "a{margin:0}\n";
  const bytes = (n) => rule.repeat(Math.floor(n / rule.length));
  // 200,000 bytes on a page: style element
  assert.deepEqual(findings(variant(cssStyle(bytes(190000)))), []);
  refuses(
    variant(cssStyle(bytes(200100))),
    /more than 200000 bytes of css on the page/,
    "style element",
  );
  // a file linked twice counts twice
  const big = { "assets/big.css": bytes(120000) };
  assert.deepEqual(findings(variant(sheetOf("assets/big.css"), big)), []);
  refuses(
    variant(sheetOf("assets/big.css", "assets/big.css"), big),
    /more than 200000 bytes of css on the page/,
    "linked twice",
  );
  // the style attribute counts
  refuses(
    variant((h) =>
      cssStyle(bytes(199990))(h).replace(
        "<main",
        '<main style="margin:0;padding:0"',
      ),
    ),
    /more than 200000 bytes of css on the page/,
    "style attribute",
  );
  // 1 MiB of css in the bundle, linked or not
  const three = Object.fromEntries(
    [1, 2, 3].map((i) => [`assets/c${i}.css`, bytes(400000)]),
  );
  refuses(
    variant((h) => h, three),
    /more than 1048576 bytes of css in the bundle/,
    "bundle",
  );
  const two = {
    "assets/c1.css": bytes(400000),
    "assets/c2.css": bytes(400000),
  };
  assert.ok(!has(findings(variant((h) => h, two)), /1048576/));
  // at most 8 stylesheet links; no query and no fragment
  const links = (n) => Array.from({ length: n }, () => "assets/s.css");
  const small = { "assets/s.css": "a{margin:0}" };
  assert.deepEqual(findings(variant(sheetOf(...links(8)), small)), []);
  refuses(
    variant(sheetOf(...links(9)), small),
    /more than 8 stylesheet links/,
    "9 links",
  );
  refuses(
    variant(sheetOf("assets/s.css?v=1"), small),
    /query or fragment|not in the bundle/,
    "query",
  );
  refuses(
    variant(sheetOf("assets/s.css#x"), small),
    /query or fragment|not in the bundle/,
    "fragment",
  );
});

test("budget (R90b): shadow blur and spread at most 64 px, plain units only", () => {
  for (const ok of [
    "0 0 64px #000",
    "0 0 4em #000",
    "0 0 4rem 0 #000",
    "0 0 48pt #000",
    "0 0 4pc #000",
    "0 0 0.5in #000",
    "0 0 1.5cm #000",
    "10mm 10mm 16mm #000",
    "100px 100px 0 0 #000",
    "0 0 8px rgba(0,0,0,.2)",
    "0 0 0 64px #000",
  ]) {
    assert.deepEqual(cssOf(`a{box-shadow:${ok}}`), [], ok);
    assert.deepEqual(cssOf(`a{text-shadow:${ok}}`), [], ok);
  }
  assert.deepEqual(cssOf("a{box-shadow:inset 0 0 8px #000}"), []);
  for (const bad of [
    "0 0 65px #000",
    "0 0 0 65px #000",
    "0 0 5em #000",
    "0 0 4.1rem #000",
    "0 0 2in #000",
    "0 0 10cm #000",
    "0 0 10% #000",
    "0 0 5vw #000",
    "0 0 5vh #000",
    "0 0 5ch #000",
    "0 0 5ex #000",
    "0 0 5 #000",
    "0 0 calc(2px + 3px) #000",
    "0 0 min(2px,3px) #000",
    "0 0 clamp(1px,2px,3px) #000",
    "0 0 5furlongs #000",
  ]) {
    assert.ok(has(cssOf(`a{box-shadow:${bad}}`), /box-shadow/), bad);
    assert.ok(has(cssOf(`a{text-shadow:${bad}}`), /text-shadow/), bad);
  }
});

test("budget (R90b): keyframes hold only transform and opacity, also in @media and -webkit-", () => {
  assert.deepEqual(
    cssOf(
      "@keyframes a{from{transform:none;opacity:0}50%{opacity:.5}to{transform:scale(2)}}",
    ),
    [],
  );
  for (const wrap of [
    (b) => `@keyframes a{${b}}`,
    (b) => `@-webkit-keyframes a{${b}}`,
    (b) => `@media (min-width:1px){@keyframes a{${b}}}`,
  ]) {
    for (const p of [
      "width:1px",
      "color:red",
      "box-shadow:0 0 1px #000",
      "margin:0",
      "background-color:red",
    ]) {
      assert.ok(
        has(
          cssOf(wrap(`from{opacity:0}to{${p}}`)),
          /@keyframes may only hold transform and opacity/,
        ),
        `${wrap("x")} ${p}`,
      );
    }
  }
  // outside a keyframes block ordinary rules keep their properties
  assert.deepEqual(
    cssOf("@keyframes a{to{opacity:1}}a{color:red;width:1px}"),
    [],
  );
});

test("budget (R90b): transition and transition-property name only paint and movement", () => {
  for (const ok of [
    "transition:none",
    "transition:opacity .2s ease",
    "transition:transform .3s cubic-bezier(.1,.2,.3,.4) 50ms,opacity 1s",
    "transition:color .2s,background-color .2s,border-color .2s,outline-color 1s",
    "transition:border-top-color 1s,border-left-color 1s,text-decoration-color 1s,fill 1s,stroke 1s",
    "transition-property:opacity,transform",
    "transition-property:none",
    "transition-duration:.3s",
  ]) {
    assert.deepEqual(cssOf(`a{${ok}}`), [], ok);
  }
  for (const bad of [
    "transition:all .2s",
    "transition:width 1s",
    "transition:background .2s",
    "transition:border .2s",
    "transition:box-shadow .2s",
    "transition:opacity 1s,height 1s",
    "transition:.2s",
    "transition:var(--t)",
    "transition-property:all",
    "transition-property:width",
    "transition-property:opacity,margin",
    "transition-property:var(--p)",
  ]) {
    assert.ok(has(cssOf(`a{${bad}}`), /transition/), bad);
  }
});

test("budget (R90b): css brackets balance, nest at most 32 deep and hold no ; { or }", () => {
  assert.deepEqual(cssOf(`a{width:${"(".repeat(32)}1px${")".repeat(32)}}`), []);
  assert.ok(
    has(
      cssOf(`a{width:${"(".repeat(33)}1px${")".repeat(33)}}`),
      /nested more than 32/,
    ),
  );
  assert.ok(has(cssOf("a{width:calc((1px}"), /brackets|inside brackets/));
  assert.ok(has(cssOf("a{width:calc(1px))}"), /do not balance/));
  assert.ok(has(cssOf("a{width:calc(1px;2px)}"), /inside brackets/));
  assert.ok(has(cssOf("a{width:calc(1px{2px)}"), /inside brackets/));
  assert.ok(
    has(cssOf("a{background:url(x}y)}"), /inside brackets|plain local path/),
  );
  assert.ok(has(cssOf("a[href=x;y]{margin:0}"), /inside brackets/));
  // a string may hold them
  assert.deepEqual(cssOf('a::before{content:"(;{}"}'), []);
  // rule blocks
  const media = (n, inner) =>
    `${"@media (min-width:1px){".repeat(n)}${inner}${"}".repeat(n)}`;
  assert.deepEqual(cssOf(media(31, "a{margin:0}")), []);
  assert.ok(has(cssOf(media(33, "a{margin:0}")), /nested more than 32/));
});

test("budget (R93): no display on head, title, meta, link, style or script; no style attribute on them", () => {
  for (const sel of [
    "head",
    "title",
    "meta",
    "link",
    "style",
    "script",
    "HEAD",
    "meta,link",
    "p,script",
    "body script",
    "html>head",
    ":is(script,p)",
    "script::before",
    "head+body",
    "a:not(title)",
  ]) {
    assert.ok(
      has(cssOf(`${sel}{display:block}`), /display may not be set on head/),
      sel,
    );
    assert.ok(
      has(
        cssOf(`@media (min-width:1px){${sel}{display:none}}`),
        /display may not be set/,
      ),
      `media ${sel}`,
    );
  }
  for (const ok of [
    ".title{display:block}",
    "#head{display:block}",
    "p{display:block}",
    "a[title]{display:block}",
    "my-style{display:block}",
    "head{color:red}",
  ]) {
    assert.deepEqual(cssOf(ok), [], ok);
  }
  const change = {
    head: (h) => h.replace("<head>", '<head style="margin:0">'),
    title: (h) => h.replace("<title>", '<title style="margin:0">'),
    meta: (h) => h.replace("<meta ", '<meta style="margin:0" '),
    link: (h) =>
      h.replace(
        "<title>",
        '<link rel="icon" href="assets/1.png" style="margin:0">\n<title>',
      ),
    style: (h) => h.replace("<style>", '<style style="margin:0">'),
  };
  for (const [el, fn] of Object.entries(change)) {
    refuses(variant(fn), /may not carry a style attribute/, el);
  }
});

test("budget (R93): stroke-dasharray and stroke-dashoffset are refused as css", () => {
  for (const p of ["stroke-dasharray:4 2", "stroke-dashoffset:3"]) {
    assert.ok(has(cssOf(`a{${p}}`), /never allowed/), p);
    refuses(
      variant(inBody(`<p style="${p}">x</p>`)),
      /never allowed/,
      `attribute ${p}`,
    );
  }
});

test("budget (R93, R94): svg files are never used by css; no svg or avif files in a Designer bundle", () => {
  assert.ok(
    has(
      cssOf("a{background:url(assets/a.svg)}"),
      /svg file may only be used by an img/,
    ),
  );
  assert.ok(has(cssOf('a{background:image-set("assets/a.svg" 1x)}'), /svg/));
  refuses(
    variant((h) => h, { "assets/a.svg": "<svg/>" }),
    /file kind that is not allowed \(\.svg\)/,
    "svg file",
  );
  refuses(
    variant((h) => h, { "assets/a.avif": "x" }),
    /avif is not an allowed image type/,
    "avif",
  );
  refuses(
    variant((h) => h, { "assets/a.AVIF": "x" }),
    /avif is not an allowed image type/,
    "AVIF",
  );
});

// image headers, built byte by byte
const u32 = (n) =>
  Buffer.from([(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255]);
const l16 = (n) => Buffer.from([n & 255, (n >> 8) & 255]);
const l24 = (n) => Buffer.from([n & 255, (n >> 8) & 255, (n >> 16) & 255]);
const l32 = (n) =>
  Buffer.from([n & 255, (n >> 8) & 255, (n >> 16) & 255, (n >>> 24) & 255]);
const pngChunk = (kind, data) =>
  Buffer.concat([u32(data.length), Buffer.from(kind), data, Buffer.alloc(4)]);
const png = (w, h, frames = []) =>
  Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk(
      "IHDR",
      Buffer.concat([u32(w), u32(h), Buffer.from([8, 6, 0, 0, 0])]),
    ),
    ...frames.map((f) =>
      pngChunk(
        "fcTL",
        Buffer.concat([
          u32(0),
          u32(f.w),
          u32(f.h),
          u32(f.x),
          u32(f.y),
          Buffer.alloc(6),
        ]),
      ),
    ),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
const gif = (sw, sh, f) =>
  Buffer.concat([
    Buffer.from("GIF89a"),
    l16(sw),
    l16(sh),
    Buffer.from([0, 0, 0]),
    Buffer.from([0x2c]),
    l16(f.l),
    l16(f.t),
    l16(f.w),
    l16(f.h),
    Buffer.from([0, 2, 1, 0, 0, 0x3b]),
  ]);
const jpeg = (w, h) =>
  Buffer.concat([
    Buffer.from([
      0xff,
      0xd8,
      0xff,
      0xc0,
      0x00,
      0x11,
      0x08,
      h >> 8,
      h & 255,
      w >> 8,
      w & 255,
    ]),
    Buffer.from([3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1, 0xff, 0xd9]),
  ]);
const webpL = (w, h) => {
  const data = Buffer.concat([
    Buffer.from([0x2f]),
    l32((w - 1) | ((h - 1) << 14)),
  ]);
  return Buffer.concat([Buffer.from("VP8L"), l32(data.length), data]);
};
const webp = (chunks) => {
  const body = Buffer.concat([Buffer.from("WEBP"), ...chunks]);
  return Buffer.concat([Buffer.from("RIFF"), l32(body.length), body]);
};
const webpX = (cw, ch, ...inner) =>
  webp([
    Buffer.from("VP8X"),
    l32(10),
    Buffer.concat([l32(0), l24(cw - 1), l24(ch - 1)]),
    ...inner,
  ]);

test("budget (R90b, R93): image headers are read, 16 megapixels each and 60 per page, frames inside the canvas", () => {
  const use = (name, bytes, times = 1) =>
    variant(inBody(`<img src="assets/${name}" alt="x">`.repeat(times)), {
      [`assets/${name}`]: bytes,
    });
  const ok = (name, bytes, times) =>
    assert.deepEqual(findings(use(name, bytes, times)), [], name);
  // sizes
  ok("big.png", png(4096, 4096));
  refuses(
    use("big.png", png(4097, 4096)),
    /more than 16 megapixels/,
    "17 megapixels",
  );
  ok("p.png", png(4096, 4096), 3);
  refuses(
    use("p.png", png(4096, 4096), 4),
    /more than 60 megapixels/,
    "four uses of 16 megapixels",
  );
  // srcset entries and css url() uses count too
  refuses(
    variant(
      inBody(
        '<img src="assets/p.png" srcset="assets/p.png 1x, assets/p.png 2x, assets/p.png 3x" alt="x">',
      ),
      { "assets/p.png": png(4096, 4096) },
    ),
    /more than 60 megapixels/,
    "src plus srcset",
  );
  // a linked stylesheet's url() uses count for the page
  refuses(
    variant(
      (h) =>
        sheetOf("assets/s.css")(h).replace(
          "</main>",
          '<img src="assets/p.png" alt="x"></main>',
        ),
      {
        "assets/p.png": png(4096, 4096),
        "assets/s.css":
          ".a{background:url(p.png)}.b{background:url(p.png)}.c{background:url(p.png)}",
      },
    ),
    /more than 60 megapixels/,
    "linked css url uses",
  );
  refuses(
    variant(
      (h) =>
        cssStyle(
          ".a{background:url(assets/p.png)}.b{background:url(assets/p.png)}.c{background:url(assets/p.png)}",
        )(h).replace("</main>", '<img src="assets/p.png" alt="x"></main>'),
      { "assets/p.png": png(4096, 4096) },
    ),
    /more than 60 megapixels/,
    "css url uses add to the img use",
  );
  // unreadable headers
  for (const [name, bytes] of [
    ["a.png", Buffer.from("not a png at all, just text")],
    ["a.gif", Buffer.from("GIF89")],
    ["a.jpg", Buffer.from([0xff, 0xd8, 0xff, 0xd9])],
    ["a.webp", Buffer.from("RIFF0000WEBPnope")],
    ["a.jpeg", Buffer.from([0x00, 0x01])],
  ]) {
    refuses(use(name, bytes), /header cannot be read/, name);
  }
  refuses(use("zero.png", png(0, 5)), /header cannot be read/, "zero width");
  // jpeg: first frame header, height 0 refused
  ok("a.jpg", jpeg(40, 30));
  refuses(use("a.jpg", jpeg(40, 0)), /header cannot be read/, "jpeg height 0");
  // gif frames inside the logical screen
  ok("a.gif", gif(10, 10, { l: 0, t: 0, w: 10, h: 10 }));
  refuses(
    use("a.gif", gif(1, 1, { l: 0, t: 0, w: 20000, h: 20000 })),
    /gif frame is larger/,
    "gif frame",
  );
  refuses(
    use("b.gif", gif(10, 10, { l: 5, t: 0, w: 10, h: 10 })),
    /gif frame is larger/,
    "gif offset",
  );
  // apng frames inside the canvas
  ok("a.png", png(10, 10, [{ w: 10, h: 10, x: 0, y: 0 }]));
  refuses(
    use("a.png", png(1, 1, [{ w: 20000, h: 20000, x: 0, y: 0 }])),
    /apng frame is larger/,
    "apng frame",
  );
  refuses(
    use("b.png", png(10, 10, [{ w: 5, h: 5, x: 6, y: 0 }])),
    /apng frame is larger/,
    "apng offset",
  );
  // webp
  ok("a.webp", webp([webpL(30, 20)]));
  ok("x.webp", webpX(30, 20, webpL(30, 20)));
  refuses(
    use("x.webp", webpX(1, 1, webpL(20000, 20000))),
    /webp bitstream or frame is larger/,
    "webp bitstream over canvas",
  );
  refuses(
    use("big.webp", webp([webpL(5000, 4000)])),
    /more than 16 megapixels/,
    "webp 20 megapixels",
  );
  // an ISO media file under an image name (avif, heic, mp4)
  const iso = Buffer.concat([
    u32(28),
    Buffer.from("ftypavif"),
    Buffer.alloc(20),
  ]);
  refuses(use("fake.png", iso), /ISO media file/, "ftyp under .png");
  refuses(use("fake.webp", iso), /ISO media file/, "ftyp under .webp");
});

test("budget: the pack says each rule of the final render budget in the prompts and the contract", () => {
  const read = (f) => readFileSync(join(PACK, f), "utf8");
  const contract = read("bundle-contract.md");
  const shared = [
    "5,000 elements",
    "100,000 bytes of text",
    "200,000 bytes of CSS",
    "1 MiB",
    "64 px",
    "`transition-property`",
    "`@keyframes`",
    "`stroke-dasharray`",
    "`stroke-dashoffset`",
    "`attr()`",
    "never AVIF",
    "60 per page",
    "8 stylesheet links",
    "16 `@font-face` rules",
    "`column-gap`",
    "no svg files",
    "no `?` and no `#`",
    "`display` on `head`",
    "32 deep",
    '`Serif` or `"serif"` count',
  ];
  for (const f of ["job-build-preview.md", "job-change-preview.md"]) {
    const t = read(f);
    for (const n of shared) assert.ok(t.includes(n), `${f} says: ${n}`);
  }
  for (const n of [
    "Page and bundle budget",
    "100,000 bytes of text",
    "200,000 bytes of CSS",
    "1 MiB of CSS in the whole bundle",
    "a file linked twice counts twice",
    '`Serif`, `SERIF`, `Sans-Serif` and `"serif"` each count as a family',
    '`"A  B"` and `"A B"` are two',
    "Never AVIF (R94)",
    "`ftyp` at bytes 4 to 8",
    "at most 20 uses of svg files per page",
    "`@-webkit-keyframes`",
    "inside `@media`",
    "an APNG frame inside its canvas",
    "A GIF frame must lie inside its logical screen",
  ]) {
    assert.ok(contract.includes(n), `the contract says: ${n}`);
  }
  assert.ok(
    !/avif/i.test(read("manifest.schema.json")),
    "no avif in the manifest schema",
  );
  assert.ok(
    !contract.includes("`column-gap`: use `gap`"),
    "column-gap is allowed now",
  );
  for (const f of ["job-build-preview.md", "job-change-preview.md"]) {
    assert.ok(!read(f).includes("(use `gap`)"), `${f} does not say use gap`);
  }
});

// ---------------------------------------------------------------------------
// Round 11: one generator, tables from the Rust source, names, paths, url base.

const HERE = fileURLToPath(new URL(".", import.meta.url));

test("generated tables: the generator re-run in memory against the Rust source gives exactly what is committed", async () => {
  const gen = await import("../scripts/gen-site-tables.mjs");
  const mod = await import("../lib/site-tables.generated.mjs");
  const fresh = gen.generate();
  const asJson = (v) => JSON.parse(JSON.stringify(v));
  assert.deepEqual(asJson(mod.CHECKER), asJson(fresh.rust.checker));
  assert.deepEqual(asJson(mod.LIMITS), asJson(fresh.rust.limits));
  assert.deepEqual(asJson(mod.DESIGNER), asJson(gen.designerView(fresh.rust)));
  const committed = readFileSync(
    join(PACK, "lib/site-tables.generated.mjs"),
    "utf8",
  );
  assert.match(
    committed,
    /^\/\/ GENERATED by agents\/ss\/designer\/scripts\/gen-site-tables\.mjs\. DO NOT EDIT/,
  );
  const contract = readFileSync(join(PACK, "bundle-contract.md"), "utf8");
  assert.equal(
    gen.currentBlock(contract),
    fresh.block,
    "the generated block of the contract is the generator output",
  );
  // the lint reads those tables, none is typed in the lint
  const names = fresh.rust.checker.cssPropertyGroups.flatMap((g) => g.names);
  assert.deepEqual([...CSS_PROPERTIES].sort(), [...names].sort());
  assert.equal(CSS_PROPERTIES.size, names.length);
  for (const n of names)
    assert.ok(contract.includes(`\`${n}\``), `the contract lists ${n}`);
  assert.deepEqual(
    [...(await import("../lib/site-rules.mjs")).SVG_ELEMENTS].sort(),
    [...fresh.rust.checker.svgElements].sort(),
  );
  const rules = await import("../lib/site-rules.mjs");
  assert.deepEqual(
    [...rules.SVG_ATTRIBUTES].sort(),
    [...fresh.rust.checker.svgAttributes].sort(),
  );
  assert.deepEqual(
    [...rules.HTML_ELEMENTS].sort(),
    fresh.rust.checker.htmlElements
      .filter((e) => !["source", "area", "map"].includes(e))
      .sort(),
  );
  for (const [el, attrs] of Object.entries(fresh.rust.checker.htmlAttributes)) {
    const got = rules.HTML_ATTRIBUTES.get(el);
    if (!got) continue; // an element the Designer removes
    for (const a of got)
      assert.ok(attrs.includes(a), `${el} ${a} is a checker attribute`);
  }
});

test("generated tables: the generator command --check passes, and a changed Rust source is noticed", async () => {
  const run = spawnSync(
    process.execPath,
    [join(HERE, "../scripts/gen-site-tables.mjs"), "--check"],
    { encoding: "utf8" },
  );
  assert.equal(run.status, 0, run.stderr);
  // a copy of the Rust source with one more css property, one more svg attribute and one more
  // device name: every committed output differs from what the generator makes of it
  const gen = await import("../scripts/gen-site-tables.mjs");
  const tmp = mkdtempSync(join(tmpdir(), "gen-"));
  try {
    for (const f of [
      "allow.rs",
      "limits.rs",
      "checks/css.rs",
      "checks/html.rs",
    ]) {
      mkdirSync(join(tmp, "crates/ss-sitecheck/src", dirname(f)), {
        recursive: true,
      });
      let t = readFileSync(
        join(gen.REPO, "crates/ss-sitecheck/src", f),
        "utf8",
      );
      if (f === "allow.rs") {
        t = t.replace(
          '    "display",\n',
          '    "display",\n    "made-up-prop",\n',
        );
        t = t.replace('    "xmlns",\n', '    "xmlns",\n    "made-up-attr",\n');
      }
      if (f === "limits.rs")
        t = t.replace('    "con",\n', '    "con",\n    "made-up-device",\n');
      writeFileSync(join(tmp, "crates/ss-sitecheck/src", f), t);
    }
    const changed = gen.generate(tmp);
    const contract = readFileSync(join(PACK, "bundle-contract.md"), "utf8");
    assert.notEqual(gen.currentBlock(contract), changed.block);
    assert.ok(changed.block.includes("`made-up-prop`"));
    assert.ok(changed.block.includes("`made-up-attr`"));
    assert.ok(changed.block.includes("`made-up-device`"));
    assert.notEqual(
      JSON.stringify(
        (await import("../lib/site-tables.generated.mjs")).CHECKER,
      ),
      JSON.stringify(changed.rust.checker),
    );
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("names (I1): an html element the checker does not list is refused; the listed ones pass", () => {
  for (const el of [
    "ins",
    "del",
    "select",
    "option",
    "fieldset",
    "legend",
    "canvas",
    "dialog",
    "center",
    "font",
    "progress",
    "hgroup",
    "menu",
    "output",
    "ruby",
    "rt",
    "search",
    "marquee",
    "blink",
    "video",
    "audio",
    "source",
    "area",
    "map",
    "track",
  ]) {
    refuses(variant(inBody(`<${el}>x</${el}>`)), /is not allowed/, el);
  }
  for (const ok of [
    '<table><tr><td colspan="2">x</td></tr></table>',
    "<details open><summary>s</summary>t</details>",
    '<button type="button">x</button>',
    '<time datetime="2026-01-01">x</time>',
    '<ol start="2"><li value="3">x</li></ol>',
    "<figure><figcaption>x</figcaption></figure>",
    '<div translate="no" data-x="1" aria-label="x">y</div>',
    "<blockquote>y</blockquote>",
  ]) {
    assert.deepEqual(findings(variant(inBody(ok))), [], ok);
  }
});

test("names (I2): an attribute is only allowed on the elements the table binds it to", () => {
  for (const bad of [
    '<table><tr><td width="10">x</td></tr></table>',
    '<div width="10">x</div>',
    '<div name="x">x</div>',
    '<a href="prices.html" media="print">x</a>',
    '<table border="1"><tr><td>x</td></tr></table>',
    '<img src="assets/1.png" alt="x" usemap="#m">',
    '<a href="prices.html" target="_blank">x</a>',
    '<p href="prices.html">x</p>',
    '<span src="assets/1.png">x</span>',
    '<img src="assets/1.png" alt="x" ismap>',
  ]) {
    refuses(variant(inBody(bad)), /attribute is not allowed/, bad);
  }
});

test("names (I3, I7): svg attributes are exactly the generated list; stroke-dasharray and stroke-dashoffset are refused as attributes too", () => {
  const path = (a) =>
    inBody(`<svg viewBox="0 0 8 8"><path d="M0 0" ${a}></path></svg>`);
  for (const a of [
    "stroke-dasharray",
    "stroke-dashoffset",
    "filter",
    "marker-end",
    "font-size",
    "overflow",
    "pointer-events",
    "shape-rendering",
    "vector-effect",
    "paint-order",
    "image-rendering",
    "transform-origin",
    "href",
    "xlink:href",
  ]) {
    refuses(variant(path(`${a}="2"`)), /attribute is not allowed/, a);
  }
  for (const a of [
    "stroke-width",
    "fill-rule",
    "pathlength",
    "stroke-opacity",
    "clip-path",
  ]) {
    assert.deepEqual(
      findings(variant(path(`${a}="${a === "clip-path" ? "none" : "1"}"`))),
      [],
      a,
    );
  }
  // the same two names as css are refused too
  assert.ok(has(cssOf("a{stroke-dasharray:4}"), /never allowed/));
});

test("names (I4): file paths follow the checker's path rules", () => {
  const extra = (name) => variant((h) => h, { [name]: png(1, 1) });
  for (const name of [
    "assets/aux.png",
    "assets/posts/con.png",
    "assets/com1.png",
    "assets/COM9.png",
    "assets/lpt3.png",
    "assets/nul.png",
    "assets/prn.png",
    "assets/nul .png",
    "assets/conin$.png",
    "assets/a:b.png",
    "assets/a<b.png",
    'assets/a"b.png',
    "assets/a|b.png",
    "assets/a?b.png",
    "assets/a*b.png",
    "assets/a.",
    "assets/a ",
    "assets//a.png",
    "assets/./a.png",
    "assets/../a.png",
    `assets/${"x".repeat(260)}.png`,
    `${"d/".repeat(16)}a.png`,
    "assets/a​b.png",
    "assets/a‮b.png",
    "assets/a\u0001b.png",
    "assets/a\\b.png",
  ]) {
    refuses(extra(name), /unsafe name/, JSON.stringify(name));
  }
  for (const ok of [
    "assets/a b.png",
    `${"d/".repeat(15)}a.png`,
    "assets/posts/3.png",
    "assets/auxiliary.png",
    "assets/console.png",
    "assets/com10.png",
  ]) {
    assert.deepEqual(findings(extra(ok)), [], ok);
  }
  // case and unicode form collide
  refuses(extra("assets/1.PNG"), /case collision/, "case");
  refuses(
    variant((h) => h, { "assets/é.png": png(1, 1), "assets/é.png": png(1, 1) }),
    /case collision/,
    "nfc",
  );
});

test("names (I5): a url() in a .css file is resolved from that css file's folder", () => {
  const link = sheetOf("assets/style.css");
  assert.deepEqual(
    findings(
      variant(link, { "assets/style.css": "body{background:url(1.png)}" }),
    ),
    [],
  );
  refuses(
    variant(link, { "assets/style.css": "body{background:url(assets/1.png)}" }),
    /not in the bundle/,
    "page-relative path inside a css file",
  );
  // in a style element the page folder applies
  assert.deepEqual(
    findings(variant(cssStyle("body{background:url(assets/1.png)}"))),
    [],
  );
  refuses(
    variant(cssStyle("body{background:url(1.png)}")),
    /not in the bundle/,
    "style element",
  );
});

test("minors: custom property names, srcset entries, meta and title only in head", () => {
  assert.deepEqual(cssOf(":root{--a-b_c:1}"), []);
  assert.deepEqual(cssOf(`:root{--${"x".repeat(62)}:1}`), []);
  assert.ok(has(cssOf(`:root{--${"x".repeat(63)}:1}`), /not allowed/));
  assert.ok(has(cssOf(":root{--a.b:1}"), /not allowed/));
  assert.ok(has(cssOf(":root{--:1}"), /not allowed/));
  const entries = (n) =>
    Array.from({ length: n }, () => "assets/1.png 1x").join(", ");
  assert.deepEqual(
    findings(
      variant(
        inBody(`<img src="assets/1.png" srcset="${entries(200)}" alt="x">`),
      ),
    ),
    [],
  );
  refuses(
    variant(
      inBody(`<img src="assets/1.png" srcset="${entries(201)}" alt="x">`),
    ),
    /more than 200 entries/,
    "srcset",
  );
  refuses(
    variant(inBody('<meta name="x" content="y">')),
    /only allowed inside <head>/,
    "meta in body",
  );
  refuses(
    variant(inBody("<title>x</title>")),
    /only allowed inside <head>/,
    "title in body",
  );
});

test("contract (I1 to I5, m2 to m10): the sentences that close the gaps are there", () => {
  const contract = readFileSync(join(PACK, "bundle-contract.md"), "utf8");
  for (const n of [
    "Generated tables",
    "GENERATED:site-tables:begin",
    "Windows device names such as `aux.png`",
    "assets/posts/aux.png",
    "resolved from the folder of that CSS file",
    "`assets/style.css` reaches `assets/1.png` with `url(1.png)`",
    "counting the quotes",
    "at most 64 bytes of letters, digits, `-` and `_`",
    "capital hex digits",
    "`mailto:` or Facebook link is exactly as it is in the facts",
    "Most count and size caps give `html_too_complex`",
    "(in `body` they are refused)",
    "A `srcset` holds at most 200 entries",
    "The whole value (weight, size, line height and family together) is at most 200 bytes",
    "`stroke-dasharray`, `stroke-dashoffset`, `filter`, `marker-end`",
    "Stricter than the checker, on purpose",
    "The `cite` attribute of `blockquote` and `q` is read as a link",
    "Never write `..` in a `url()`",
  ]) {
    assert.ok(contract.includes(n), `the contract says: ${n}`);
  }
  for (const f of ["job-build-preview.md", "job-change-preview.md"]) {
    const t = readFileSync(join(PACK, f), "utf8");
    for (const n of [
      "Generated tables",
      "`select`",
      "`stroke-dasharray` on an svg element",
      "`aux.png`",
      "folder of that css file",
    ]) {
      assert.ok(t.includes(n), `${f} says: ${n}`);
    }
  }
});

test("names: cite on blockquote and q is read as a link and must point inside the bundle (probe, ss-sitecheck gives broken_link)", () => {
  refuses(variant(inBody('<q cite="x">y</q>')), /cite/, "q cite");
  refuses(
    variant(inBody('<blockquote cite="https://example.test/">y</blockquote>')),
    /cite/,
    "blockquote cite",
  );
  assert.deepEqual(
    findings(variant(inBody('<q cite="prices.html">y</q>'))),
    [],
  );
  assert.deepEqual(findings(variant(inBody('<q cite="#top">y</q>'))), []);
  refuses(
    variant(sheetOf("assets/style.css"), {
      "assets/style.css": "body{background:url(../assets/1.png)}",
    }),
    /not in the bundle/,
    "no .. in a url()",
  );
});

// ---------------------------------------------------------------------------
// Round 12 (R96): the contract and prompts are never looser than the checker; the lint
// closes the cheap gaps the re-review found (P1 to P12) and the rest is written down.

const svgIn = (markup) => inBody(`<svg viewBox="0 0 8 8">${markup}</svg>`);
const GRAD =
  '<defs><linearGradient id="g"><stop offset="0" stop-color="red"/></linearGradient></defs>';

test("R96 P1: xmlns and xmlns:xlink only with their exact namespace values", () => {
  assert.deepEqual(
    findings(
      variant(
        inBody(
          '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 8 8"><path d="M0 0"/></svg>',
        ),
      ),
    ),
    [],
  );
  refuses(
    variant(
      inBody(
        '<svg xmlns="http://example.test/ns" viewBox="0 0 8 8"><path d="M0 0"/></svg>',
      ),
    ),
    /xmlns must be the svg namespace/,
    "xmlns value",
  );
  refuses(
    variant(
      inBody(
        '<svg xmlns:xlink="http://example.test/x" viewBox="0 0 8 8"><path d="M0 0"/></svg>',
      ),
    ),
    /xmlns:xlink must be/,
    "xmlns:xlink value",
  );
});

test("R96 P2: shadow lengths with an exponent are read as numbers", () => {
  for (const v of ["6.5e1px", "1e2px", "1E2px", "1e+2px", ".65e2px"])
    assert.ok(
      has(cssOf(`a{box-shadow:0 0 ${v} red}`), /over 64 px/),
      `${v} is over 64 px`,
    );
  assert.ok(has(cssOf("a{box-shadow:0 0 1e2 red}"), /blur and spread/), "1e2");
  assert.deepEqual(cssOf("a{box-shadow:0 0 6e0px red}"), []);
  assert.deepEqual(cssOf("a{box-shadow:0 0 6.4e1px red}"), []);
  assert.deepEqual(cssOf("a{box-shadow:0 0 1e1px 2e0px red}"), []);
  assert.ok(
    has(cssOf("a{text-shadow:0 0 1px 1e2px red}"), /over 64 px/),
    "spread exponent",
  );
  // only a colour function may sit in a shadow
  assert.ok(has(cssOf("a{box-shadow:0 0 1px foo(2)}"), /colours/), "function");
  assert.deepEqual(cssOf("a{box-shadow:0 0 1px oklch(0.5 0.1 20)}"), []);
});

test("R96 P3/N1: the byte cap of the font shorthand is on the whole value, the names on the family part", () => {
  assert.deepEqual(cssOf("a{font:700 16px/1.4 Georgia,serif}"), []);
  const padded = `a{font:italic${" ".repeat(200)}16px serif}`;
  assert.ok(has(cssOf(padded), /longer than 200 bytes/), "whole value");
  // font-family keeps its own cap
  assert.ok(
    has(cssOf(`a{font-family:${"A".repeat(201)}}`), /longer than 200 bytes/),
  );
  const contract = readFileSync(join(PACK, "bundle-contract.md"), "utf8");
  assert.ok(
    contract.includes(
      "The whole value (weight, size, line height and family together) is at most 200 bytes",
    ),
  );
  assert.ok(
    !contract.includes(
      "every comma separated name in it counts toward the 8 names, 200 bytes and 16 families",
    ),
    "the old ambiguous sentence is gone",
  );
});

test("R96 P4: an image-set entry is a quoted path or a url(), then at most a resolution", () => {
  assert.ok(
    has(cssOf("a{background:image-set(assets/1.png 1x)}"), /image-set/),
    "bare path",
  );
  assert.ok(
    has(cssOf('a{background:image-set("assets/1.png" 1x 2x)}'), /resolution/),
    "two resolutions",
  );
  assert.ok(
    has(cssOf('a{background:image-set("assets/1.png" fast)}'), /resolution/),
    "word",
  );
  assert.deepEqual(
    cssOf('a{background:image-set("assets/1.png" 1x, url(assets/2.png) 2x)}'),
    [],
  );
  assert.deepEqual(cssOf('a{background:image-set("assets/1.png")}'), []);
});

test("R96 P5: svg url(#id) in exactly the forms the checker takes; stop-color is not one of them", () => {
  const ok = (v, attr = "fill") =>
    assert.deepEqual(
      findings(variant(svgIn(`${GRAD}<path d="M0 0" ${attr}='${v}'/>`))),
      [],
      `${attr}=${v}`,
    );
  ok("url(#g)");
  ok("url(#g) none");
  ok("url(#g)", "stroke");
  ok("url(#g)", "clip-path");
  ok("url(#g)", "mask");
  for (const v of [
    "URL(#g)",
    'url("#g")',
    "url( #g)",
    "url(#g.x)",
    "url(#g )x y)",
    "url(#)",
    "url(#g) none;x",
    "url(assets/1.png)",
  ])
    refuses(
      variant(svgIn(`${GRAD}<path d="M0 0" fill='${v}'/>`)),
      /fill attribute/,
      v,
    );
  refuses(
    variant(svgIn(`${GRAD}<path d="M0 0" stop-color="url(#g)"/>`)),
    /stop-color attribute/,
    "stop-color url",
  );
  const contract = readFileSync(join(PACK, "bundle-contract.md"), "utf8");
  assert.ok(!/`mask` or `stop-color` value that uses `url\(\)`/.test(contract));
  assert.ok(
    contract.includes("not in `stop-color` or any other attribute"),
    "contract names stop-color as refused",
  );
});

test("R96 P6: inside a clipPath or mask only fill and stroke may hold a url(", () => {
  assert.deepEqual(
    findings(
      variant(
        svgIn(
          `${GRAD}<mask id="m"><rect width="2" height="2" fill="url(#g)"/></mask>`,
        ),
      ),
    ),
    [],
  );
  for (const [tag, attr] of [
    ["clipPath", "clip-path"],
    ["mask", "mask"],
    ["mask", "clip-path"],
  ])
    refuses(
      variant(
        svgIn(
          `${GRAD}<${tag} id="m"><rect width="2" height="2" ${attr}="url(#g)"/></${tag}>`,
        ),
      ),
      /inside a clipPath or mask/,
      `${tag} ${attr}`,
    );
  // after the mask is closed the same attribute is fine again
  assert.deepEqual(
    findings(
      variant(
        svgIn(
          `${GRAD}<mask id="m"><rect width="2" height="2"/></mask><rect width="2" height="2" clip-path="url(#g)"/>`,
        ),
      ),
    ),
    [],
  );
});

test("R96 P7: the images of icon and apple-touch-icon links count toward the 60 megapixels", () => {
  for (const rel of ["icon", "apple-touch-icon"]) {
    const link = `<link rel="${rel}" href="assets/p.png">`;
    refuses(
      variant(
        (h) => h.replace("<title>", `${link}${link}${link}${link}<title>`),
        {
          "assets/p.png": png(4096, 4096),
        },
      ),
      /more than 60 megapixels/,
      rel,
    );
    assert.deepEqual(
      findings(
        variant((h) => h.replace("<title>", `${link}${link}<title>`), {
          "assets/p.png": png(4096, 4096),
        }),
      ),
      [],
      `${rel} x2 is 32 megapixels`,
    );
  }
});

test("R96 P8: 2,000 files, 8 MiB for one file, 25 MiB in all, 1 MiB for manifest.json", () => {
  const files = {};
  for (let i = 0; i < 2000; i++) files[`assets/f${i}.png`] = "x";
  refuses(
    variant((h) => h, files),
    /most allowed is 2000/,
    "2,000 files",
  );
  refuses(
    variant((h) => h, { "assets/big.png": Buffer.alloc(8 * 1048576 + 1) }),
    /most allowed for one file/,
    "8 MiB",
  );
  const many = {};
  for (let i = 0; i < 4; i++)
    many[`assets/m${i}.png`] = Buffer.alloc(7 * 1048576);
  refuses(
    variant((h) => h, many),
    /in all, the most allowed is/,
    "25 MiB",
  );
  const map = variant((h) => h);
  map.set("manifest.json", Buffer.alloc(1048577, 0x20));
  refuses(map, /manifest.json is over/, "manifest bytes");
});

test("R96 P9: script, data and vbscript urls are found after character references and hidden control characters; url( is refused outside style", () => {
  for (const v of [
    "jav&#9;ascript:x",
    "java&#x0A;script:x",
    " data:text/html,x",
    "vbscript:x",
    "&#106;avascript:x",
    "java&Tab;script:x",
    "da\tta:x",
  ])
    refuses(
      variant(inBody(`<div class="${v}">x</div>`)),
      /script or data url/,
      v,
    );
  // words attributes may say anything, links are judged as links
  assert.deepEqual(
    findings(variant(inBody('<div title="javascript: is a word">x</div>'))),
    [],
  );
  refuses(
    variant(inBody('<a href="jav&#9;ascript:x">x</a>')),
    /not one derived|hidden|external|script/,
    "href",
  );
  for (const a of ["class", "data-x", "id"])
    refuses(
      variant(inBody(`<div ${a}="url(assets/1.png)">x</div>`)),
      /may not hold url\(/,
      a,
    );
  refuses(
    variant(inBody('<div class="image-set(x)">x</div>')),
    /may not hold url\(/,
    "image-set",
  );
});

test("R96 P10: placeholder text is found in alt, title, aria-label, meta content and the title, after decoding and across tags", () => {
  const ph = /placeholder text/;
  refuses(
    variant(inBody('<img src="assets/1.png" alt="[COMPANY NAME]">')),
    ph,
    "alt",
  );
  refuses(
    variant(inBody('<div title="{{ phone }}">x</div>')),
    ph,
    "title attr",
  );
  refuses(
    variant(inBody('<div aria-label="Lorem ipsum">x</div>')),
    ph,
    "aria-label",
  );
  refuses(
    variant((h) =>
      h.replace(
        "<title>",
        '<meta name="description" content="lorem ipsum"><title>',
      ),
    ),
    ph,
    "meta content",
  );
  refuses(
    variant((h) => h.replace("</title>", " [YOUR NAME]</title>")),
    ph,
    "title",
  );
  refuses(variant(inBody("<p>&#91;COMPANY NAME&#93;</p>")), ph, "references");
  refuses(variant(inBody("<p>LOR<b>EM</b> IPSUM</p>")), ph, "split by a tag");
  refuses(variant(inBody("<p>[ AB C]</p>")), ph, "digits and spaces first");
  assert.deepEqual(findings(variant(inBody("<p>[ok] [x1]</p>"))), []);
});

test("R96 P11: no text outside body", () => {
  refuses(
    variant((h) => h.replace("</head>", "stray words</head>")),
    /inside <body>/,
    "text in head",
  );
  refuses(
    variant((h) => h.replace("<body", "stray words<body")),
    /inside <body>/,
    "text in html",
  );
});

test("R96 P12: manifest.json is never an img src, a link target or a css url()", () => {
  refuses(
    variant(inBody('<img src="manifest.json" alt="x">')),
    /json file/,
    "img src",
  );
  refuses(
    variant(inBody('<a href="manifest.json">x</a>')),
    /json file/,
    "a href",
  );
  refuses(
    variant(cssStyle(".a{background:url(manifest.json)}")),
    /json file/,
    "css url",
  );
  refuses(
    variant((h) =>
      h.replace("<title>", '<link rel="icon" href="manifest.json"><title>'),
    ),
    /json file/,
    "icon link",
  );
});

test("R96 N3: a css property group without a comment is its own group", async () => {
  const gen = await import("../scripts/gen-site-tables.mjs");
  const src = `pub const CSS_PROPERTIES: &[&[&str]] = &[
    // First group.
    &[
        "a",
        "b",
    ],
    &[
        "c",
    ],
    // Third group.
    &["d"],
];`;
  const g = gen.nestedGroups(src, "CSS_PROPERTIES");
  assert.deepEqual(
    g.map((x) => x.names),
    [["a", "b"], ["c"], ["d"]],
  );
  assert.equal(g[0].title, "First group");
  assert.equal(g[2].title, "Third group");
  assert.ok(g[1].title.length > 0 && g[1].title !== g[0].title);
});

test("R96 N2: every number and word list in the job prompts comes from the generated tables", async () => {
  const { LIMITS, CHECKER } = await import("../lib/site-tables.generated.mjs");
  const fmt = (n) => n.toLocaleString("en-US");
  const MiB = 1048576;
  const L = LIMITS;
  const phrases = [
    `${fmt(L.pageElements)} elements`,
    `${fmt(L.pageTextBytes)} bytes of text`,
    `${fmt(L.cssPageBytes)} bytes of CSS`,
    `${L.cssBundleBytes / MiB} MiB in the bundle`,
    `${L.cssShadowPx} px`,
    `${L.cssShadowLayers} layers`,
    `${L.cssFontFamilyNames} names and ${L.cssFontFamilyBytes} bytes in a \`font-family\``,
    `${L.cssFamiliesPerBundle} font families and ${L.cssFontFacesPerBundle} \`@font-face\` rules`,
    `${L.cssContentBytes} bytes`,
    `${L.cssNesting} deep`,
    `${L.svgReferenceCap} \`url(#...)\` references`,
    `${L.svgContainerCap} children`,
    `${fmt(L.svgElementCap)} svg elements`,
    `${L.pageStylesheetLinks} stylesheet links`,
    `${L.imageMaxPixels / MiB} megapixels each`,
    `${L.pageMaxPixels / MiB} per page`,
    `${L.pageMaxPixels / MiB} megapixels`,
    `${MAX_DEPTH} levels`,
    `at most ${fmt(L.max_files)} files, ${L.max_total_bytes / MiB} MB in all, ${L.max_file_bytes / MiB} MB for one file`,
    `at most ${L.cssFontFamilyBytes} bytes as a whole value`,
  ];
  const allowed = new Set();
  for (const v of [
    ...Object.values(L),
    ...Object.values(L).map((v) => v / MiB),
    MAX_DEPTH,
    L.max_total_bytes / MiB,
  ]) {
    allowed.add(String(v));
    allowed.add(fmt(v));
  }
  for (const f of ["job-build-preview.md", "job-change-preview.md"]) {
    const t = readFileSync(join(PACK, f), "utf8");
    const step = t
      .split("\n")
      .find((l) => l.startsWith("4. Build the website."));
    assert.ok(step, `${f} has step 4`);
    for (const p of phrases) assert.ok(step.includes(p), `${f} says: ${p}`);
    // word lists
    for (const w of CHECKER.cssTransitionProperties)
      assert.ok(
        step.includes(`\`${w}\``),
        `${f} names the transition property ${w}`,
      );
    for (const w of ["serif", "sans-serif", "system-ui"])
      assert.ok(
        CHECKER.genericFamilies.includes(w),
        `${w} is a generic family`,
      );
    for (const w of CHECKER.imageExtensions)
      assert.ok(step.includes(`\`${w}\``), `${f} names the image type ${w}`);
    for (const w of CHECKER.cssAtRules.filter((x) => !x.includes("webkit")))
      assert.ok(step.includes(`\`@${w}\``), `${f} names the at-rule ${w}`);
    for (const w of [
      "filter",
      "backdrop-filter",
      "mix-blend-mode",
      "clip-path",
      "mask",
      "columns",
      "stroke-dasharray",
      "stroke-dashoffset",
    ])
      assert.ok(
        CHECKER.cssNeverProperties.includes(w),
        `${w} is a never property`,
      );
    const allProps = new Set(CHECKER.cssPropertyGroups.flatMap((g) => g.names));
    for (const w of [
      "background-blend-mode",
      "perspective",
      "will-change",
      "contain",
      "content-visibility",
      "all",
    ])
      assert.ok(!allProps.has(w), `${w} is not an allowed property`);
    // no stale number: every number of 4 or more in step 4 must come from the tables
    const text = step
      .replace(/http:\/\/[^\s`]+/g, "")
      .replace(/6\.5e1px/g, "")
      .replace(/\bcom1\b/g, "");
    for (const n of text.match(/\d[\d,]*/g)) {
      const value = Number(n.replace(/,/g, ""));
      if (value < 4) continue;
      assert.ok(allowed.has(n), `${f}: the number ${n} is not a table value`);
    }
  }
});

test("R96 N2/P1: the namespace strings in the contract are the ones in the checker source", () => {
  const rust = readFileSync(
    join(PACK, "../../../crates/ss-sitecheck/src/checks/html.rs"),
    "utf8",
  );
  const contract = readFileSync(join(PACK, "bundle-contract.md"), "utf8");
  for (const ns of [
    "http://www.w3.org/2000/svg",
    "http://www.w3.org/1999/xlink",
  ]) {
    assert.ok(rust.includes(`"${ns}"`), `the checker names ${ns}`);
    assert.ok(contract.includes(ns), `the contract names ${ns}`);
  }
});

test("R96: the contract lists what the lint does not check", () => {
  const contract = readFileSync(join(PACK, "bundle-contract.md"), "utf8");
  for (const n of [
    "**The lint does not check** (R96)",
    "the site checker is the final word",
    "html token caps",
    "Character references",
    "Anything the checker adds later",
  ])
    assert.ok(contract.includes(n), `the contract says: ${n}`);
});
