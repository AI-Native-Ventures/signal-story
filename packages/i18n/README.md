# @signal-story/i18n

Every UI string goes through `t("key")`. English only until Phase 6.

## Where strings live

| File | Keys |
| --- | --- |
| `locales/en.json` | the library's own strings (`fields`, `frames`, `lists`, `shells`, `status`, `surfaces`: what `packages/ui` components read). Loaded by every surface. Nothing else goes here |
| `locales/ss-admin/legacy.en.json` | the keys of the first desktop screens (`discovery.*`, `addLead.*`, `signIn.*`, ...), names unchanged, at the top level. Loaded only by the desktop. A screen that moves to its own file takes its keys out of this one |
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

## What a screen may read (R42)

A screen reads only the keys of its **own** file (`Terms.tsx` reads `client.terms.*`, `AddLead.tsx` reads
`admin.add-lead.*`: the file name in kebab case) and its surface's shared file (`client.common.*` from
`ss-client/common.en.json`, `admin.common.*`). The source scan (`tools/pixel/ss-screen-rules.mjs`, run by each app's
screen tests) fails on any other key in a screen: another screen's file, the other surface (`admin.*` in a client
screen), or the old global `en.json`. A client screen's key must be a literal (or a template such as
``t(`client.terms.points.${id}`)`` whose literal start names the file). The first desktop screens still read un-prefixed
`ss-admin/legacy.en.json` keys; the desktop test runs the scan with `legacyKeys: true` until each moves to its own file.
Library components (`packages/ui`) read `en.json`: that is what the shared file is for.
The scan also refuses an alias of `t` (`import { t as tr }`, `const { t: tr } = ...`, `const tr = t`) and any import from
`@signal-story/i18n` other than `{ t }`, and reads every spelling of the call (`t (`, `t?.(`, `i18n.t(`).

## How the files are found

`src/catalogue.ts` holds the rules (`buildCatalogue`). `#locale-files` (see `imports` in `package.json`) is the list of
files, picked by condition:

| Where | File | Holds |
| --- | --- | --- |
| Node (tests, scripts) | `src/files.node.ts` | every `ss-*` folder, read from disk |
| Vite with condition `ss-client` (`portals/client/vite.config.ts`) | `src/files.client.ts` | `ss-client` only |
| Vite with condition `ss-admin` (`desktop/vite.config.ts`, `desktop/vite.ss-harness.config.ts`) | `src/files.admin.ts` | `ss-admin` only (including `legacy.en.json`) |
| Vite, no surface (the component gallery) | `src/files.vite.ts` | every `ss-*` folder |

So no admin string (every value of every `ss-admin` file, checked one by one) is in the client portal bundle and no client string is in
the desktop bundle (tests: `portals/client/tests/unit/bundle.test.ts`, `desktop/src/ss/harness/bundle.test.mjs`). A new app that ships strings sets its
own condition the same way. Adding a file needs no list to edit.

## Commands

`pnpm -C packages/i18n test` and `pnpm -C packages/i18n typecheck`.
