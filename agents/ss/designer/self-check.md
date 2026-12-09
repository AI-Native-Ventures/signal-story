# Designer self check

Run these five checks on the finished bundle before you call `submit_bundle`. They are the five checks a person sees on the Previews review screen (admin board PreviewReview), and the five keys of `self_check` in `manifest.json`.

Every key is an object: `{ "ok": true }` or `{ "ok": false, "note": "what is wrong" }`. A `note` is optional when `ok` is `true` and should be added when `ok` is `false`. Notes are plain and short. No em-dashes.

## 1. `details_match` (Name, address and phone match)

- The business name on every page is the name in `facts.name`.
- The address on the contact page is the address in `facts.address`.
- Every Call button is a `tel:` link to `facts.phone`. Every WhatsApp button is a `https://wa.me/` link to `facts.whatsapp` (or `facts.phone` when there is no separate WhatsApp number).
- No other phone number appears on any page or post.

## 2. `prices_from_own_page` (Prices come from their own page)

- Every price on a page or in a post is on the business's Facebook page or Google listing (`listing.facebook.prices` or `listing`), with the same amount and the same words ("from R450" stays "from R450").
- No price is invented, rounded, added up or lowered. No discount, special offer or free gift.
- If the business has no prices on its own pages, show none and say "Call or WhatsApp for prices". Set this check to `ok` with a note.

## 3. `photos_match_business` (Photos show this business)

- Every file in `manifest.photos` shows this business or what it really sells. A barber shop photo on a hair salon site fails.
- A photo of the business's own work, shop or team from its own page or the owner is fine (`owner_page` or `owner_upload`).
- Stock photos (`stock_pexels`) are allowed only when they show what the business really sells and no person is in them. Never a stock photo of a person.
- `depicts_people` and `matches_business` are true to what the photo shows.
- A photo of a person you cannot identify as belonging to this business: ask first. Leave it out, or set `unsure` to `true`.

## 4. `spelling` (Spelling)

- Read every page and every post once, slowly. Fix every spelling mistake, including the business's own words where they are plainly wrong (but never change a name).
- Words are short and plain. No dashes used as decoration, and no em-dashes at all.

## 5. `works_on_phone` (Works on a phone)

- At 390 wide, every page has a viewport meta tag, no sideways scrolling, text you can read without zooming, and tap targets you can hit with a thumb.
- The Call and WhatsApp buttons are on screen on every page.
- All links are relative (no leading slash), all images load from inside the bundle, and every image has alt text.
- The four screenshots in `review/` show the pages as they really look.

## When a check fails

1. Fix it if you can, build the bundle again and run all five checks again.
2. If you cannot fix it, or you are not sure, write `"ok": false` with a short note, or set `unsure` to `true`. The system then holds the preview back and a person looks. This is the right outcome. It is better than a wrong preview going to an owner.
3. Never write `"ok": true` to get past a check.

## Other things that hold a preview back

- A blocking finding from the bundle check, after your last try.
- `unsure` set to `true`, or any `ok` set to `false`.
- One clean preview in every ten is held for a person to look at. You do nothing for this one.
