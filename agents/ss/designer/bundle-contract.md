# Website bundle contract

What Designer builds and what the system checks. Every site is unique. This contract is the only fixed part.

## Layout of `bundle.zip`

```
index.html, prices.html, gallery.html, contact.html    (relative links only, no leading /)
assets/*                                               (own photos first; every file listed in manifest.photos)
review/home-390.png, prices-390.png, gallery-390.png, contact-390.png
manifest.json
```

- The zip root is the bundle. No folder around it.
- `assets/` may have sub-folders (for example `assets/posts/`). Every file under it is listed in `manifest.photos`, and every listed photo is in the zip.
- The seven post images are files under `assets/` and are listed in `manifest.photos` too.
- The job gives photo names only, as `photos/<n>.<ext>` in the job working folder (R57). The Designer copies the photos it uses into `assets/` and references them only by local paths. A page or post never loads an image from another site.
- Paths are lower case, use `/`, never start with `/` and never contain `..`. The checker refuses more than that: Windows device names such as `aux.png`, `con.css`, `nul` or `com1.png` (with any extension, in any folder, so `assets/posts/aux.png` too), a colon, a name ending in a dot or a space, names over 260 bytes, paths more than 16 folders deep, and more. The full rule is under "File names and kinds" in the generated tables below. Name files like `assets/1.png`, `assets/posts/3.png`.
- A page may inline its own CSS in a `<style>` tag, or use extra `.css` files. There is no JavaScript at all: no script elements, no `.js` files and no `on*` attributes, inline or from another site.

## `manifest.json`

The exact shape is `manifest.schema.json`.

```
{ "version": 1,
  "pages": [ { "file", "title" } x 4 ],
  "photos": [ { "file", "source": "owner_page" | "owner_upload" | "stock_pexels" | "generated",
                "depicts_people": bool, "matches_business": bool } ],
  "posts": [ 7 x { "n": 1..7, "caption", "image" } ],
  "self_check": { "details_match", "prices_from_own_page", "photos_match_business",
                  "spelling", "works_on_phone" },   each { "ok": bool, "note"? }
  "review_shots": [ 4 paths ],
  "unsure": bool,
  "tries": int }
```

- `source` says where the photo came from. A photo without `source` is refused.
- `tries` counts the upload you are making now, starting at 1.
- `unsure` is `true` when a person should look before the owner does.

## Limits

- At most 2,000 files, 25 MB in total, 8 MB for one file.
- Allowed file types for a Designer bundle: html, css, png, jpg, jpeg, webp, gif, and the root `manifest.json`. See the site checker rules below.
- A photo over 1.5 MB gets a warning. Make images small.

## Site checker rules

The site checker accepts a strict list of what a page may hold and refuses everything else, whatever it is (finding `html_not_allowed`, or `html_too_complex` when a page is too big). These are the rules in plain words. Follow every one. They come from the site checker (P3-T04 and its render budget P3-T04b, rulings R59, R61, R71, R73, R74, R87, R90b, R93, R94). The real gate is that Rust checker (`ss-sitecheck`). The file `lib/site-rules.mjs` in this pack is only a lint for the example bundle, not a second checker (R76); the example bundle is also run through `ss-sitecheck` itself (built from the render budget at 526897f), which gives no findings.

**Files**

- No JavaScript: no script elements, no `.js` files, no on* attributes (`onclick`, `onload` and every other attribute that starts with `on`).
- No `.json` file except the root `manifest.json`. No `.svg` files; draw an svg inline in the page if you need one.
- Images are `png`, `jpg`, `jpeg`, `webp` or `gif`. Never AVIF (R94). Every file is local and listed as the contract says above.
- `manifest.json` (and any `.json` file) is data, never a resource: it is never an `img` `src`, a `srcset` entry, a link `href`, an `a` link or a CSS `url()`. The checker refuses every one with `broken_link`.

**Every page**

- Start with `<!doctype html>`. Then explicit `html`, `head` and `body` elements, once each, each closed with its end tag.
- Close every HTML element with its end tag. Only `img`, `br`, `hr`, `meta`, `link`, `wbr` and `col` have no end tag, and they never get one. Elements inside an svg may self-close (`<path/>`).
- Images only: no `video`, `audio`, `source`, `track` or `area` (and no image map).
- The only charset declarations allowed are `<meta charset="utf-8">`, the first element in `head` and inside the first 1024 bytes, and, if you want it, one `meta` with `http-equiv="content-type"` whose content names utf-8. Nothing else declares a charset.
- Exactly one viewport meta, and its content is exactly `width=device-width, initial-scale=1`.
- The business name is in the title and in a visible `h1` (not hidden, not `display:none`). Write the name as it is in the facts.
- `head` holds only `meta`, `title`, `link` and `style`. `meta` and `title` are allowed only in `head` (in `body` they are refused), the Designer also keeps `link` in `head`, and `style` may also sit in `body`. Nothing is inside `title` or `style` that starts with `<`. No text outside `body`: a word directly inside `html` or `head` (between the elements) is refused.
- A `meta` with `http-equiv` is only a content-type that says utf-8. A `link` has a local `href` and a rel that is exactly stylesheet, icon or apple-touch-icon (a stylesheet link points only at a `.css` file), nothing else (no preload, no preconnect, no manifest).
- No comments, no CDATA, no `<!` or `<?` constructs. No `iframe`, `frame`, `object`, `embed`, `base`, `template`, `noscript`, `math`, `form`, `input` or `textarea`.
- No placeholder text, no em-dash in the words, an `alt` on every image. Placeholder text is a bracketed ALL CAPS token such as `[COMPANY NAME]` (at least 3 capital letters, at most 40 characters of capitals, digits, spaces, `_`, `-` and `&`), a `{{ token }}` of at most 80 characters, and `lorem ipsum`. The checker looks for them, and for em-dashes, in the words of the page, in the `alt`, `title`, `aria-label` and `placeholder` attributes, in the `content` of a `meta` and in the `<title>`, after character references are decoded (`&#91;COMPANY NAME&#93;` is found) and with the tags between words removed (`LOR<b>EM</b> IPSUM` is found).
- Never more than 5,000 elements on one page (html and svg together), and never nested deeper than 64 levels. The rest of the page budget is under "Page and bundle budget" below.

**Resources and links**

- Every image, stylesheet, `srcset` entry and css `url()` is a relative path to a file that is in the bundle. No `http`, no `//`, no colon, no backslash, no leading `/`, no query, no `data:` and no `javascript:` url, anywhere. That holds for `vbscript:` too, in every attribute that is not a words attribute (`alt`, `title`, `content`, `placeholder`, `label`, `summary`, `abbr`, `value`, `aria-*` and `data-*` are words), however it is written: character references are decoded first, and tabs, newlines, other control characters and spaces at the start do not hide it (`jav&#9;ascript:` and ` data:` are found). A `url(` or `image-set(` is allowed only in a `style` attribute, a `style` element and a `.css` file, and, as exactly `url(#id)`, in the svg attributes under "Inline svg". Every other attribute with a `url(` or `image-set(` in it is refused.
- An `a` link is a relative path to one of the four pages, a `#id` on the same page, or one of these external targets, written exactly in this canonical form and no other (the text of a `tel:`, `mailto:` or Facebook link is exactly as it is in the facts: no `?subject=`, no capital letter changed, no trailing `/`, no `m.` host): the `tel:` link of the business phone (for example `tel:+27825550142`); `https://wa.me/<whatsapp number, digits only>`; the same wa.me link with `?text=` and nothing but the canonical encoding of `Hi <business name>` (every character except letters, digits, `-`, `_`, `.` and `~` becomes `%XX` with capital hex digits and non-ASCII letters as UTF-8 bytes, so a space is `%20` and never `+`, and `%C3%A9` is right and `%c3%a9` is refused, with no other query part); a `mailto:` link when the facts have an email; the Facebook page when the facts have it. Every other external link is refused.

**CSS** (a `style` element, a `style` attribute and a `.css` file are all the same)

- There is no backslash, no `@import`, and no `//` anywhere in CSS, comments included. So no `// note`, and no comment such as `/* see http://... */`.
- CSS has no comments at all. A `/*` anywhere is refused. Leave every note out of the CSS.
- CSS holds only printable ASCII characters, the space and the newline. No tab, no carriage return, no invisible or non-ASCII character.
- In a `style` element or a `style` attribute a `url()` path is resolved from the page folder (the bundle root), so `url(assets/1.png)`. In a `.css` file a `url()` path is resolved from the folder of that CSS file, not from the page: `assets/style.css` reaches `assets/1.png` with `url(1.png)`, and `url(assets/1.png)` there points at `assets/assets/1.png`, which is not in the bundle (`broken_link`). Never write `..` in a `url()`. Every `url()`, `src()` and `image-set()` argument is a plain local path made only of letters, digits, `_`, `-`, `.` and `/` (for example `assets/1.png`), and the file is in the bundle. No query, no `#`, no colon, no space, no escape.
- A quoted string in CSS is printable ASCII with no backslash, no `//` and no colon.
- Only these at-rules: `@media`, `@keyframes` (and `@-webkit-keyframes`) and `@font-face`. `@import` and every other at-rule is refused. No container queries.
- Only the CSS properties in the generated tables below, and custom properties (`--name`: at most 64 bytes of letters, digits, `-` and `_`). Any other property is refused, so never use: `filter`, `backdrop-filter`, `mix-blend-mode`, `background-blend-mode`, `clip-path`, `mask` and every `mask-*`, `columns` and every `column-*` except `column-gap`, `stroke-dasharray`, `stroke-dashoffset`, `perspective`, `will-change`, `contain`, `container` and `container-*`, `content-visibility`, and `all`.
- `box-shadow`, `text-shadow`, `@keyframes`, `transition`, fonts and `content` have caps, see "Page and bundle budget" below.
- A `url()`, `src()` or `image-set()` in CSS never points at an svg file. Every `image-set()` entry is a quoted local path or a `url()`, then at most one resolution such as `2x`: `image-set("assets/1.png" 1x)` and `image-set(url(assets/1.png) 2x)` are fine, a bare `image-set(assets/1.png 1x)` is refused.

**Page and bundle budget** (R90b, R93, R94). Most count and size caps give `html_too_complex`; a few (shadow layers, nesting depth) and every other rule here give `html_not_allowed`. Either one blocks the upload.

- The `font` shorthand is measured twice. The whole value (weight, size, line height and family together) is at most 200 bytes. Its family part (everything after the size and the optional line height, keywords included) has at most 8 comma separated names, and each name counts toward the 16 families of the bundle. `font:700 16px/1.4 Georgia,serif` is fine. A `srcset` holds at most 200 entries.
- Text: at most 100,000 bytes of text on a page. White space is free. The `<title>` text and the text of the `alt`, `title`, `aria-label`, `aria-description`, `placeholder` and `value` attributes count too. Style text does not.
- CSS size: at most 200,000 bytes of CSS on a page, counting its `style` elements, its `style` attributes and the file of every stylesheet link (a file linked twice counts twice). At most 1 MiB of CSS in the whole bundle.
- Stylesheet links: at most 8 per page. The `href` ends in `.css` and has no `?` and no `#`.
- Fonts: a `font-family` value has at most 8 names and at most 200 bytes (for the `font` shorthand see the first bullet of this section). The bundle has at most 16 distinct font family names and at most 16 `@font-face` rules. No `var()` in `font-family` or `font`. A family counts by its name as written without the quotes: `Open Sans`, `"Open Sans"` and `'Open Sans'` are one family, `"A  B"` and `"A B"` are two. Only the words under "Font family words that cost nothing" in the generated tables are free, and only written in lower case without quotes. `Serif`, `SERIF`, `Sans-Serif` and `"serif"` each count as a family.
- `content`: at most 64 bytes counting the quotes (so `content:"` plus 62 characters is the longest), no `var()`, no `attr()`.
- Shadows: `box-shadow` and `text-shadow` have at most 4 layers, no `var()`, and blur and spread of at most 64 px in each layer. Write them in `px`, `em`, `rem` (16 px), `pt`, `pc`, `in`, `cm`, `mm` or `q`, or as a plain 0. No `%`, `vw`, `vh`, `ch`, `ex`, no other unitless number, no `calc()`, `min()` or `clamp()`. A number with an exponent is a number: `6.5e1px` is 65 px and is refused, `1e2` is a unitless 100. Only the third and later lengths of a layer (blur, spread and what follows) are measured. A function in a shadow must be a colour function (`rgb`, `rgba`, `hsl`, `hsla`, `hwb`, `lab`, `lch`, `oklab`, `oklch`, `color`, `color-mix`).
- Keyframes: `@keyframes` (and `@-webkit-keyframes`, also inside `@media`) hold only `transform` and `opacity` declarations.
- Transitions: `transition` and `transition-property` name only `transform`, `opacity`, `color`, `background-color`, `border-color` (and its four side forms), `outline-color`, `text-decoration-color`, `fill`, `stroke` or `none`. Never `all`, `background`, `border`, `width`, `box-shadow`, a `var()`, or a `transition` with no property named.
- Never `stroke-dasharray` or `stroke-dashoffset`, as a CSS property or as an svg attribute.
- Brackets: the `(` and `[` in CSS balance, nest at most 32 deep and hold no `;`, `{` or `}` outside a string. Rule blocks nest at most 32 deep.
- `display` is never set in a rule whose selector has `head`, `title`, `meta`, `link`, `style` or `script` as a type selector (inside `@media` too), and those six elements carry no `style` attribute.
- Svg files: never put one in the bundle, draw inline. The checker would take an svg file only through `img src`, `srcset` or an icon link, never through CSS, and at most 20 uses of svg files per page.
- Images: header-checked, no pixel decoded. Each image is at most 16 megapixels, the images of one page at most 60 megapixels together, each use counted (images used by a linked stylesheet count for the page, and so do the images of a `rel="icon"` and a `rel="apple-touch-icon"` link). The header must be readable. A GIF frame must lie inside its logical screen, an APNG frame inside its canvas, a WebP bitstream or frame inside its canvas, a JPEG is read from its first frame header (height 0 is refused). Use ordinary still photos. A file with `ftyp` at bytes 4 to 8 is refused whatever its name, and so is every `.avif` file, used or not.

**Inline svg**

- Only the svg elements in the generated tables below. There is no svg `use` element, no `image`, no `a`, no `script`.
- A `url(` or `image-set(` is allowed in an svg attribute only in `fill`, `stroke`, `clip-path` and `mask` (not in `stop-color` or any other attribute), and only in exactly this form: lower case `url(#id)` with no quotes and no space inside, the `id` made only of letters, digits, `_` and `-`, and nothing after the `)` but a plain word or `#word` (for example `fill="url(#g)"` or `fill="url(#g) none"`). Never a file, a link, a quoted id or `URL(#g)`. Inside a `clipPath` or `mask`, no attribute except `fill` and `stroke` may hold `url(` at all.
- `xmlns` on an svg is exactly `http://www.w3.org/2000/svg` and `xmlns:xlink` is exactly `http://www.w3.org/1999/xlink`; any other value is refused. The only other attributes with a colon in an svg are `xml:lang` and `xml:space`.
- The svg limits are summed over the whole page, over every svg on it: at most 200 `url(#...)` references, at most 200 children across all the `mask`, `clipPath`, `pattern`, `marker` and `filter` elements together, and at most 2,000 svg elements.
- No `href` and no `xlink:href` on any svg element.
- Only the svg attributes in the generated tables below, nothing else. That is a short list: `stroke-dasharray`, `stroke-dashoffset`, `filter`, `marker-end`, `font-size`, `overflow`, `pointer-events`, `shape-rendering`, `vector-effect`, `paint-order`, `image-rendering` and `transform-origin` are all refused as svg attributes (use CSS for what CSS allows). No `href` and no `xlink:href`.

**Allowed attributes** (R74). An attribute that is not on the lists in the generated tables below is refused, and each extra attribute is allowed only on the elements named there: `width` and `height` only on `img`, `name` only on `meta` and `button`, `media` only on `meta`, `link` and `style`, and so on. The `cite` attribute of `blockquote` and `q` is read as a link: it must be the path of a file in the bundle or a `#id`, so leave it out. Never use `ping`, `srcdoc`, `download`, `target`, `formaction`, `contenteditable`, `accesskey` or anything unusual.

**The lint does not check** (R96)

The JavaScript lint in `lib/` is a helper, not the judge. Every rule above and in the generated tables binds you whether or not the lint reports it, and the site checker is the final word. Today the lint does not check these, so never rely on a clean lint for them:

- The html token caps (300,000 tokens in a page, 2,000,000 in the bundle, under "File names and kinds" below), and the same for the deepest svg nesting counted from the `svg` element (the lint only holds a whole page to 64 levels).
- Character references: the lint decodes every numeric reference and a short list of named ones (`&Tab;`, `&NewLine;`, `&colon;`, `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&lpar;`, `&rpar;`, `&sol;`, `&num;`, `&period;`, `&comma;`, `&semi;`, `&nbsp;`). The checker decodes all of them, so never write a character reference where a plain character will do.
- Placeholder text is matched by the lint with a slightly different (stricter) pattern, and it reads every `meta` `content`, not only the description. Only the rule written above counts.
- The CSS reader of the lint follows the rules in this contract but is not the checker's parser. A value shape the contract does not name (an odd function, an unusual escape-free token) can pass the lint and still be refused.
- Image headers: the lint reads png, apng, gif, jpeg and webp headers for the pixel counts and the container rules, not every malformed header the checker refuses, and it does not give the large image warning.
- Anything the checker adds later. The generated tables are regenerated from its source, the lint is not.

<!-- GENERATED:site-tables:begin. Do not edit by hand: run `node agents/ss/designer/scripts/gen-site-tables.mjs`. Source: crates/ss-sitecheck/src/allow.rs, limits.rs, checks/css.rs. -->

## Generated tables

These tables are generated from the site checker source. They are the whole truth about names: anything not listed is refused (`html_not_allowed`). The Designer pack is stricter than the checker in the few places named under "Stricter than the checker".

**HTML elements** (anything else is refused; `svg` and what is inside it is under Svg elements)

- The document: `html`, `head`, `body`, `meta`, `title`, `link`, `style`.
- Sections and text blocks: `header`, `nav`, `main`, `section`, `article`, `aside`, `footer`, `h1`, `h2`, `h3`, `h4`, `h5`, `h6`, `p`, `div`, `address`, `blockquote`, `pre`, `figure`, `figcaption`, `hr`.
- Lists: `ul`, `ol`, `li`, `dl`, `dt`, `dd`.
- Inline text: `a`, `span`, `strong`, `em`, `b`, `i`, `u`, `s`, `small`, `mark`, `sub`, `sup`, `br`, `wbr`, `abbr`, `cite`, `code`, `kbd`, `samp`, `var`, `dfn`, `q`, `bdi`, `bdo`, `time`, `data`.
- Images: `img`, `picture`.
- Tables: `table`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td`, `caption`, `colgroup`, `col`.
- Inert widgets: `details`, `summary`, `button`, `label`.

Never allowed, whatever else is said: `plaintext`, `xmp`, `noembed`, `noframes`, `noscript`, `iframe`, `frame`, `frameset`, `object`, `embed`, `applet`, `base`, `math`, `template`, `textarea`, `form`, `input`, `script`.

**HTML attributes**

- On every element: `id`, `class`, `style`, `lang`, `dir`, `title`, `hidden`, `tabindex`, `role`, `translate`, any `aria-*` and any `data-*`. The `style` attribute is judged as CSS.
- Extra attributes, element by element (an attribute is only allowed on the elements named here; an element that is not listed carries only the attributes above):
  - `meta`: `charset`, `name`, `content`, `http-equiv`, `media`.
  - `link`: `rel`, `href`, `type`, `media`, `sizes`.
  - `style`: `media`, `type`.
  - `a`: `href`, `rel`, `hreflang`, `type`.
  - `img`: `src`, `srcset`, `sizes`, `alt`, `width`, `height`, `loading`, `decoding`, `fetchpriority`.
  - `td`: `colspan`, `rowspan`, `headers`, `scope`, `abbr`.
  - `th`: `colspan`, `rowspan`, `headers`, `scope`, `abbr`.
  - `col`: `span`.
  - `colgroup`: `span`.
  - `ol`: `start`, `type`, `reversed`.
  - `li`: `value`.
  - `blockquote`: `cite`.
  - `q`: `cite`.
  - `time`: `datetime`.
  - `data`: `value`.
  - `details`: `open`.
  - `button`: `type`, `name`, `value`, `disabled`.
  - `label`: `for`.
- Refused on every element: `ping`, `attributionsrc`, `browsingtopics`, `sharedstoragewritable`, `adauctionheaders`, `privatetoken`, `background`, `poster`, `action`, `formaction`, `srcdoc`, `manifest`, `xlink:href` and every attribute whose name starts with `on`.

**Svg elements** (inline only): `svg`, `g`, `path`, `circle`, `rect`, `line`, `polyline`, `polygon`, `ellipse`, `defs`, `lineargradient`, `radialgradient`, `stop`, `clippath`, `mask`, `symbol`. There is no `use`, `image`, `a`, `script`, `filter`, `pattern` or `marker` element.

**Svg attributes** (the whole list, besides the global ones above; `href` and `xlink:href` are refused on every svg element): `xmlns`, `xmlns:xlink`, `xml:lang`, `xml:space`, `version`, `viewbox`, `preserveaspectratio`, `width`, `height`, `focusable`, `x`, `y`, `x1`, `y1`, `x2`, `y2`, `cx`, `cy`, `r`, `rx`, `ry`, `fx`, `fy`, `d`, `points`, `transform`, `pathlength`, `fill`, `fill-opacity`, `fill-rule`, `stroke`, `stroke-width`, `stroke-opacity`, `stroke-linecap`, `stroke-linejoin`, `stroke-miterlimit`, `opacity`, `color`, `display`, `visibility`, `clip-path`, `clip-rule`, `clippathunits`, `mask`, `maskunits`, `maskcontentunits`, `offset`, `stop-color`, `stop-opacity`, `gradientunits`, `gradienttransform`, `spreadmethod`.

**CSS**

- At-rules: `@media`, `@keyframes`, `@-webkit-keyframes`, `@font-face`. Every other at-rule is refused.
- Never allowed as a property (also with a `-webkit-` or `-moz-` prefix): `filter`, `backdrop-filter`, `mix-blend-mode`, `clip-path`, `columns`, `mask`, `stroke-dasharray`, `stroke-dashoffset`, every `mask-*` and every `column-*` except `column-gap`.
- `transition` and `transition-property` may name only: `transform`, `opacity`, `color`, `background-color`, `border-color`, `border-top-color`, `border-right-color`, `border-bottom-color`, `border-left-color`, `outline-color`, `text-decoration-color`, `fill`, `stroke`, `none`.
- Font family words that cost nothing, only written exactly like this in lower case and without quotes: `serif`, `sans-serif`, `monospace`, `cursive`, `fantasy`, `system-ui`, `ui-serif`, `ui-sans-serif`, `ui-monospace`, `ui-rounded`, `emoji`, `math`, `fangsong`, `inherit`, `initial`, `unset`, `revert`, `revert-layer`, `caption`, `icon`, `menu`, `message-box`, `small-caption`, `status-bar`.
- Allowed properties (and custom properties `--name`):
  - Box model and layout: `display`, `position`, `top`, `right`, `bottom`, `left`, `inset`, `inset-block`, `inset-block-start`, `inset-block-end`, `inset-inline`, `inset-inline-start`, `inset-inline-end`, `z-index`, `float`, `clear`, `overflow`, `overflow-x`, `overflow-y`, `visibility`, `box-sizing`, `width`, `height`, `min-width`, `min-height`, `max-width`, `max-height`, `aspect-ratio`, `margin`, `margin-top`, `margin-right`, `margin-bottom`, `margin-left`, `margin-block`, `margin-block-start`, `margin-block-end`, `margin-inline`, `margin-inline-start`, `margin-inline-end`, `padding`, `padding-top`, `padding-right`, `padding-bottom`, `padding-left`, `padding-block`, `padding-block-start`, `padding-block-end`, `padding-inline`, `padding-inline-start`, `padding-inline-end`, `object-fit`, `object-position`, `vertical-align`, `order`, `cursor`, `pointer-events`, `user-select`, `scroll-behavior`, `scroll-margin-top`, `scroll-padding-top`, `table-layout`, `caption-side`, `empty-cells`, `list-style`, `list-style-type`, `list-style-position`, `content`.
  - Flex and grid: `flex`, `flex-basis`, `flex-direction`, `flex-flow`, `flex-grow`, `flex-shrink`, `flex-wrap`, `align-content`, `align-items`, `align-self`, `justify-content`, `justify-items`, `justify-self`, `place-content`, `place-items`, `place-self`, `gap`, `row-gap`, `grid-gap`, `grid-row-gap`, `grid`, `grid-area`, `grid-auto-columns`, `grid-auto-flow`, `grid-auto-rows`, `grid-column`, `grid-column-end`, `grid-column-start`, `grid-row`, `grid-row-end`, `grid-row-start`, `grid-template`, `grid-template-areas`, `grid-template-columns`, `grid-template-rows`.
  - Typography: `font`, `font-family`, `font-size`, `font-style`, `font-weight`, `font-variant`, `font-display`, `src`, `unicode-range`, `letter-spacing`, `line-height`, `word-spacing`, `text-align`, `text-decoration`, `text-decoration-color`, `text-decoration-line`, `text-decoration-style`, `text-decoration-thickness`, `text-underline-offset`, `text-transform`, `text-indent`, `text-overflow`, `text-shadow`, `white-space`, `word-break`, `overflow-wrap`, `word-wrap`, `hyphens`, `direction`, `text-size-adjust`, `-webkit-text-size-adjust`, `-webkit-font-smoothing`, `-moz-osx-font-smoothing`.
  - Colour and background: `color`, `opacity`, `accent-color`, `background`, `background-attachment`, `background-clip`, `background-color`, `background-image`, `background-origin`, `background-position`, `background-position-x`, `background-position-y`, `background-repeat`, `background-size`, `fill`, `fill-opacity`, `stroke`, `stroke-width`, `stroke-linecap`, `stroke-linejoin`, `stroke-opacity`.
  - Border, outline and shadow: `border`, `border-top`, `border-right`, `border-bottom`, `border-left`, `border-color`, `border-style`, `border-width`, `border-top-color`, `border-right-color`, `border-bottom-color`, `border-left-color`, `border-top-style`, `border-right-style`, `border-bottom-style`, `border-left-style`, `border-top-width`, `border-right-width`, `border-bottom-width`, `border-left-width`, `border-radius`, `border-top-left-radius`, `border-top-right-radius`, `border-bottom-left-radius`, `border-bottom-right-radius`, `border-collapse`, `border-spacing`, `outline`, `outline-color`, `outline-offset`, `outline-style`, `outline-width`, `box-shadow`.
  - Movement: `transform`, `transform-origin`, `translate`, `rotate`, `scale`, `transition`, `transition-delay`, `transition-duration`, `transition-property`, `transition-timing-function`, `animation`, `animation-delay`, `animation-direction`, `animation-duration`, `animation-fill-mode`, `animation-iteration-count`, `animation-name`, `animation-play-state`, `animation-timing-function`.
  - Added in R90b: `column-gap`, `grid-column-gap`, `-webkit-line-clamp`, `line-clamp`, `-webkit-box-orient`, `text-wrap`, `font-variant-numeric`, `inline-size`, `block-size`, `min-inline-size`, `min-block-size`, `max-inline-size`, `max-block-size`, `scroll-snap-type`, `scroll-snap-align`, `scroll-snap-stop`, `border-inline`, `border-block`, `border-inline-start`, `border-inline-end`, `border-block-start`, `border-block-end`, `border-inline-color`, `border-inline-style`, `border-inline-width`, `border-block-color`, `border-block-style`, `border-block-width`, `border-inline-start-color`, `border-inline-start-style`, `border-inline-start-width`, `border-inline-end-color`, `border-inline-end-style`, `border-inline-end-width`, `border-block-start-color`, `border-block-start-style`, `border-block-start-width`, `border-block-end-color`, `border-block-end-style`, `border-block-end-width`, `border-start-start-radius`, `border-start-end-radius`, `border-end-start-radius`, `border-end-end-radius`.

**File names and kinds**

- Kinds in a Designer bundle: `html`, `css`, `png`, `jpg`, `jpeg`, `webp`, `gif`, `json` (`json` is only the root `manifest.json`). The checker itself also reads `svg`, `woff2`, `txt`, `ico`; a Designer bundle holds none of them.
- At most 2,000 files, 25 MB in all, 8 MB for one file; an image over 1.5 MB gets a warning.
- A file path is refused (`path_traversal`) when it is empty, longer than 260 bytes, more than 16 segments deep, starts with `/`, has an empty, `.` or `..` segment, holds a backslash, a colon, a control character, an invisible or direction changing character (U+061C, U+200B to U+200F, U+2028 to U+202E, U+2060 to U+2069, U+FEFF, U+FFF9 to U+FFFB), or any of `<`, `>`, `"`, `|`, `?`, `*`.
- A path segment may not end in a dot or a space, and its name before the first dot (trailing spaces ignored, any case) may not be a Windows device name: `con`, `prn`, `aux`, `nul`, `conin$`, `conout$`, `com1`, `com2`, `com3`, `com4`, `com5`, `com6`, `com7`, `com8`, `com9`, `com¹`, `com²`, `com³`, `lpt1`, `lpt2`, `lpt3`, `lpt4`, `lpt5`, `lpt6`, `lpt7`, `lpt8`, `lpt9`, `lpt¹`, `lpt²`, `lpt³`. So `aux.png`, `nul .css` and `assets/posts/com1.png` are refused.
- Two paths that are the same once case and unicode form are ignored are refused (a case collision).
- `manifest.json` has at most 1,048,576 bytes (1 MiB). A page has at most 300,000 html tokens (tags, comments and text runs), 2,000,000 in the whole bundle. A tag carries at most 100 attributes (repeats count) and no attribute value is longer than 1,048,576 bytes.

**Stricter than the checker, on purpose**

- No `source`, `area`, `map` elements (images only, no image map).
- No `target` on `a` and no `usemap`, `ismap` on `img`.
- No `.svg`, `.woff2`, `.txt` or `.ico` files.

<!-- GENERATED:site-tables:end -->

## What the bundle check blocks

If any of these is found, the upload is rejected. The answer of `submit_bundle` only says so; call `get_job` to see the finding codes and their details. Fix them and upload again.

- `missing_index`, `too_many_files`, `too_big`, `file_too_big`, `bad_extension`
- `path_traversal`
- `manifest_invalid`, `posts_count` (not exactly 7), `missing_review_shots`
- `placeholder_text` (text such as [COMPANY NAME] or lorem ipsum)
- `phone_mismatch` (a `tel:` link that is not the business phone), `no_call_button`, `no_whatsapp_button`, `name_missing`
- `broken_link`, `root_relative_link` (any `href` or `src` that starts with a single `/`; the preview is served under its own path, so it would break)
- `remote_script`, `hotlinked_image`, `external_form`
- `html_not_allowed` (anything outside the site checker rules above), `html_too_complex`
- `person_photo_stock` (a stock photo that shows people)
- `missing_viewport`

## What the bundle check warns about

- `missing_alt` (an image with no alt text)
- `em_dash` (an em-dash in the text)
- `large_image` (over 1.5 MB)

## Review screenshots

Four screenshots at 390 wide, one per page, at the four paths in the layout. An admin sees these four, and nothing else, when they review a held preview. They must show the pages as the owner will see them.

## Example

`examples/good-bundle` is a small bundle that follows this contract. It is a fixture: its images are tiny solid colours, not real photos or real screenshots.
