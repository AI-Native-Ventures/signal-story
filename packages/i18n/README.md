# @signal-story/i18n

Every UI string goes through `t("key")`. English only until Phase 6.

## Where strings live

| File | Keys |
| --- | --- |
| `locales/en.json` | the shared strings (library components, the admin screens built before Phase 3) |
| `locales/ss-client/<file>.en.json` | `client.<file>.*` (the client portal) |
| `locales/ss-admin/<file>.en.json` | `admin.<file>.*` (the admin app) |

**A screen task adds one new file and never edits a shared JSON**, so two screens never conflict.
Example: `locales/ss-client/terms.en.json` holds `{ "title": "..." }`, read as `t("client.terms.title")`.

## The rules (strict, and the same for every screen)

- The file name is lower case letters, digits and hyphens, then `.en.json` (`settings-plans.en.json`).
  The folder is `ss-client` or `ss-admin`. Anything else fails with `bad locale file name` or `unknown locale folder`.
- Two files with the same prefix fail with `duplicate locale file: client.terms`. This also catches names that differ
  only by letter case, and a prefix that `en.json` already owns.
- A file is a JSON object. Every leaf is a string (groups may nest). No arrays: use a key per line.
- `{name}` placeholders are filled by `t(key, { name })`. A missing value throws.
- An unknown key throws `missing translation: <key>`. There is no fallback text.
- All of this fails when the catalogue loads (the app, the harness or the test does not start), never as a blank label.

## How the files are found

`src/catalogue.ts` holds the rules (`buildCatalogue`). `#locale-files` (see `imports` in `package.json`) is the list of
files: `src/files.node.ts` reads the folders from disk in Node (tests, scripts), `src/files.vite.ts` is a Vite glob in a
browser bundle (the "browser" condition picks it). Adding a file needs no list to edit.

## Commands

`pnpm -C packages/i18n test` and `pnpm -C packages/i18n typecheck`.
