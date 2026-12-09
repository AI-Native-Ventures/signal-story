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
- A page may inline its own CSS in a `<style>` tag, or use extra `.css` files. No scripts from other sites. An inline script is allowed only when the page really needs it.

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
- Allowed file types: html, css, js, json, svg, png, jpg, jpeg, webp, avif, gif, woff2, txt, xml, ico.
- A photo over 1.5 MB gets a warning. Make images small.

## What the bundle check blocks

If any of these is found, the upload is rejected. The answer of `submit_bundle` only says so; call `get_job` to see the finding codes and their details. Fix them and upload again.

- `missing_index`, `too_many_files`, `too_big`, `file_too_big`, `bad_extension`
- `path_traversal`
- `manifest_invalid`, `posts_count` (not exactly 7), `missing_review_shots`
- `placeholder_text` (text such as [COMPANY NAME] or lorem ipsum)
- `phone_mismatch` (a `tel:` link that is not the business phone), `no_call_button`, `no_whatsapp_button`, `name_missing`
- `broken_link`, `root_relative_link` (any `href` or `src` that starts with a single `/`; the preview is served under its own path, so it would break)
- `remote_script`, `hotlinked_image`, `external_form`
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
