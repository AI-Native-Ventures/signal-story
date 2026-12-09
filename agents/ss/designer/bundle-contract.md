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
- Paths are lower case, use `/`, never start with `/` and never contain `..`.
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
- Allowed file types for a Designer bundle: html, css, png, jpg, jpeg, webp, avif, gif, and the root `manifest.json`. See the site checker rules below.
- A photo over 1.5 MB gets a warning. Make images small.

## Site checker rules

The site checker accepts a strict list of what a page may hold and refuses everything else, whatever it is (finding `html_not_allowed`, or `html_too_complex` when a page is too big). These are the rules in plain words. Follow every one. They come from the site checker (P3-T04, rulings R59, R61, R71, R73, R74). The real gate is that Rust checker (`ss-sitecheck`). The file `lib/site-rules.mjs` in this pack is only a lint for the example bundle, not a second checker (R76); a later sweep runs the example through `ss-sitecheck` itself.

**Files**

- No JavaScript: no script elements, no `.js` files, no on* attributes (`onclick`, `onload` and every other attribute that starts with `on`).
- No `.json` file except the root `manifest.json`. No `.svg` files; draw an svg inline in the page if you need one.
- Images are `png`, `jpg`, `jpeg`, `webp`, `avif` or `gif`. Every file is local and listed as the contract says above.

**Every page**

- Start with `<!doctype html>`. Then explicit `html`, `head` and `body` elements, once each, each closed with its end tag.
- Close every HTML element with its end tag. Only `img`, `br`, `hr`, `meta`, `link`, `wbr` and `col` have no end tag, and they never get one. Elements inside an svg may self-close (`<path/>`).
- Images only: no `video`, `audio`, `source`, `track` or `area` (and no image map).
- The only charset declarations allowed are `<meta charset="utf-8">`, the first element in `head` and inside the first 1024 bytes, and, if you want it, one `meta` with `http-equiv="content-type"` whose content names utf-8. Nothing else declares a charset.
- Exactly one viewport meta, and its content is exactly `width=device-width, initial-scale=1`.
- The business name is in the title and in a visible `h1` (not hidden, not `display:none`). Write the name as it is in the facts.
- `head` holds only `meta`, `title`, `link` and `style`. Nothing is inside `title` or `style` that starts with `<`.
- A `meta` with `http-equiv` is only a content-type that says utf-8. A `link` has a local `href` and a rel that is exactly stylesheet, icon or apple-touch-icon (a stylesheet link points only at a `.css` file), nothing else (no preload, no preconnect, no manifest).
- No comments, no CDATA, no `<!` or `<?` constructs. No `iframe`, `frame`, `object`, `embed`, `base`, `template`, `noscript`, `math`, `form`, `input` or `textarea`.
- No placeholder text, no em-dash in the words, an `alt` on every image.
- Never more than 10,000 elements on one page, and never nested deeper than 64 levels.

**Resources and links**

- Every image, stylesheet, `srcset` entry and css `url()` is a relative path to a file that is in the bundle. No `http`, no `//`, no colon, no backslash, no leading `/`, no query, no `data:` and no `javascript:` url, anywhere.
- An `a` link is a relative path to one of the four pages, a `#id` on the same page, or one of these external targets, written exactly in this canonical form and no other: the `tel:` link of the business phone (for example `tel:+27825550142`); `https://wa.me/<whatsapp number, digits only>`; the same wa.me link with `?text=` and nothing but the canonical encoding of `Hi <business name>` (every character except letters, digits, `-`, `_`, `.` and `~` becomes `%XX`, so a space is `%20` and never `+`, with no other query part); a `mailto:` link when the facts have an email; the Facebook page when the facts have it. Every other external link is refused.

**CSS** (a `style` element, a `style` attribute and a `.css` file are all the same)

- There is no backslash, no `@import`, and no `//` anywhere in CSS, comments included. So no `// note`, and no comment such as `/* see http://... */`.
- CSS has no comments at all. A `/*` anywhere is refused. Leave every note out of the CSS.
- CSS holds only printable ASCII characters, the space and the newline. No tab, no carriage return, no invisible or non-ASCII character.
- Every `url()`, `src()` and `image-set()` argument is a plain local path made only of letters, digits, `_`, `-`, `.` and `/` (for example `assets/1.png`), and the file is in the bundle. No query, no `#`, no colon, no space, no escape.
- A quoted string in CSS is printable ASCII with no backslash, no `//` and no colon.
- Only these at-rules: `@media`, `@keyframes` (and `@-webkit-keyframes`) and `@font-face`. `@import` and every other at-rule is refused. No container queries.
- Only the CSS properties in the list below, and custom properties (`--name`). Any other property is refused, so never use: `filter`, `backdrop-filter`, `mix-blend-mode`, `background-blend-mode`, `clip-path`, `mask` and every `mask-*`, `columns` and every `column-*` (including `column-gap`: use `gap`), `perspective`, `will-change`, `contain`, `container` and `container-*`, `content-visibility`, and `all`.
- `box-shadow` and `text-shadow` have at most 4 layers (4 values separated by commas) and no `var()`.

The allowed CSS properties (R87):

- Box model and layout: `display`, `position`, `top`, `right`, `bottom`, `left`, `inset`, `inset-block`, `inset-block-start`, `inset-block-end`, `inset-inline`, `inset-inline-start`, `inset-inline-end`, `z-index`, `float`, `clear`, `overflow`, `overflow-x`, `overflow-y`, `visibility`, `box-sizing`, `width`, `height`, `min-width`, `min-height`, `max-width`, `max-height`, `aspect-ratio`, `margin`, `margin-top`, `margin-right`, `margin-bottom`, `margin-left`, `margin-block`, `margin-block-start`, `margin-block-end`, `margin-inline`, `margin-inline-start`, `margin-inline-end`, `padding`, `padding-top`, `padding-right`, `padding-bottom`, `padding-left`, `padding-block`, `padding-block-start`, `padding-block-end`, `padding-inline`, `padding-inline-start`, `padding-inline-end`, `object-fit`, `object-position`, `vertical-align`, `order`, `cursor`, `pointer-events`, `user-select`, `scroll-behavior`, `scroll-margin-top`, `scroll-padding-top`, `table-layout`, `caption-side`, `empty-cells`, `list-style`, `list-style-type`, `list-style-position`, `content`.
- Flex and grid: `flex`, `flex-basis`, `flex-direction`, `flex-flow`, `flex-grow`, `flex-shrink`, `flex-wrap`, `align-content`, `align-items`, `align-self`, `justify-content`, `justify-items`, `justify-self`, `place-content`, `place-items`, `place-self`, `gap`, `row-gap`, `grid-gap`, `grid-row-gap`, `grid`, `grid-area`, `grid-auto-columns`, `grid-auto-flow`, `grid-auto-rows`, `grid-column`, `grid-column-end`, `grid-column-start`, `grid-row`, `grid-row-end`, `grid-row-start`, `grid-template`, `grid-template-areas`, `grid-template-columns`, `grid-template-rows`.
- Typography (`src`, `font-display` and `unicode-range` are for `@font-face`): `font`, `font-family`, `font-size`, `font-style`, `font-weight`, `font-variant`, `font-display`, `src`, `unicode-range`, `letter-spacing`, `line-height`, `word-spacing`, `text-align`, `text-decoration`, `text-decoration-color`, `text-decoration-line`, `text-decoration-style`, `text-decoration-thickness`, `text-underline-offset`, `text-transform`, `text-indent`, `text-overflow`, `text-shadow`, `white-space`, `word-break`, `overflow-wrap`, `word-wrap`, `hyphens`, `direction`, `text-size-adjust`, `-webkit-text-size-adjust`, `-webkit-font-smoothing`, `-moz-osx-font-smoothing`.
- Colour and background: `color`, `opacity`, `accent-color`, `background`, `background-attachment`, `background-clip`, `background-color`, `background-image`, `background-origin`, `background-position`, `background-position-x`, `background-position-y`, `background-repeat`, `background-size`, `fill`, `fill-opacity`, `stroke`, `stroke-width`, `stroke-linecap`, `stroke-linejoin`, `stroke-opacity`.
- Border, outline and shadow: `border`, `border-top`, `border-right`, `border-bottom`, `border-left`, `border-color`, `border-style`, `border-width`, `border-top-color`, `border-right-color`, `border-bottom-color`, `border-left-color`, `border-top-style`, `border-right-style`, `border-bottom-style`, `border-left-style`, `border-top-width`, `border-right-width`, `border-bottom-width`, `border-left-width`, `border-radius`, `border-top-left-radius`, `border-top-right-radius`, `border-bottom-left-radius`, `border-bottom-right-radius`, `border-collapse`, `border-spacing`, `outline`, `outline-color`, `outline-offset`, `outline-style`, `outline-width`, `box-shadow`.
- Movement: `transform`, `transform-origin`, `translate`, `rotate`, `scale`, `transition`, `transition-delay`, `transition-duration`, `transition-property`, `transition-timing-function`, `animation`, `animation-delay`, `animation-direction`, `animation-duration`, `animation-fill-mode`, `animation-iteration-count`, `animation-name`, `animation-play-state`, `animation-timing-function`.

**Inline svg**

- Only these elements: `svg`, `g`, `path`, `circle`, `rect`, `line`, `polyline`, `polygon`, `ellipse`, `defs`, `linearGradient`, `radialGradient`, `stop`, `clipPath`, `mask`, `symbol`. There is no svg `use` element, no `image`, no `a`, no `script`.
- A `fill`, `stroke`, `clip-path`, `mask` or `stop-color` value that uses `url()` points only at a `#id` in the same svg, never at a file or a link.
- The svg limits are summed over the whole page, over every svg on it: at most 200 `url(#...)` references, at most 200 children across all the `mask`, `clipPath`, `pattern`, `marker` and `filter` elements together, and at most 2,000 svg elements.
- No `href` and no `xlink:href` on any svg element.
- Only svg presentation attributes (for example `viewBox`, `d`, `fill`, `stroke`, `stroke-width`, `cx`, `cy`, `r`, `x`, `y`, `width`, `height`, `transform`, `opacity`, `offset`, `stop-color`). No `href` and no `xlink:href`.

**Allowed attributes** (R74). An attribute that is not on this list is refused, so never use `ping`, `srcdoc`, `download`, `target`, `formaction`, `contenteditable`, `accesskey` or anything unusual.

- On every element: `id`, `class`, `style`, `lang`, `dir`, `title`, `hidden`, `tabindex`, `role`, any `aria-*` and any `data-*`.
- Normal per element attributes: `href`, `src`, `srcset`, `sizes`, `alt`, `width`, `height`, `loading`, `decoding`, `rel`, `type`, `name`, `content`, `charset`, `media`, `for`, and `http-equiv` on a content-type meta.
- Inside an svg: the svg presentation attributes above, plus the global ones.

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
