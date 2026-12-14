# @signal-story/i18n

Every UI string goes through `t("key")`. English only until Phase 6.

In short: client portal strings are in `locales/ss-client/<screen>.en.json` (`client.<screen>.*`), entrepreneur portal strings in `locales/ss-entrepreneur/<screen>.en.json` (`entrepreneur.<screen>.*`), admin screen strings in `locales/ss-admin/<screen>.en.json` (`admin.<screen>.*`) or, for the older desktop screens, `ss-admin/legacy.en.json`, admin-only library strings in `ss-admin/library.en.json`, and only keys a client-facing library component reads in `locales/en.json`; `client.*` is reserved for the client portal and `entrepreneur.*` for the entrepreneur portal.

## Where strings live

| File | Keys |
| --- | --- |
| `locales/en.json` | the keys a client-facing library component reads (`fields.otp`, `frames.chart`, `frames.coach`, `lists.chat`, `shells.brand`, `shells.tabBar`, `shells.topBar`, `status.done`, `status.needsAttention`, `surfaces.*`). Loaded by every surface. Nothing admin-only goes here |
| `locales/ss-admin/library.en.json` | the keys of library components only the admin portal draws (`shells.adminNav`, `shells.settingsLayout`, `lists.breadcrumb`, `lists.channels`, `lists.message`, `frames.browser`, `status.agents`, `status.audio`, and the connection and computer badges `status.connected`, `notConnected`, `checking`, `online`, `offline`, `standingBy`), same key names, merged key by key into the shared groups. Loaded only by the desktop (and the gallery) |
| `locales/ss-admin/legacy.en.json` | the keys of the first desktop screens (`discovery.*`, `addLead.*`, `signIn.*`, ...), names unchanged, at the top level. Loaded only by the desktop. A screen that moves to its own file takes its keys out of this one |
| `locales/ss-client/<file>.en.json` | `client.<file>.*` (the client portal) |
| `locales/ss-entrepreneur/<file>.en.json` | `entrepreneur.<file>.*` (the entrepreneur portal) |
| `locales/ss-admin/<file>.en.json` | `admin.<file>.*` (the admin app). Example: `ss-admin/client.en.json` is `admin.client.*`, the admin Client screen (a top-level `client` key is reserved for the client portal, so that screen cannot keep it in `legacy.en.json`) |

**A screen task adds one new file and never edits a shared JSON**, so two screens never conflict.
Example: `locales/ss-client/terms.en.json` holds `{ "title": "..." }`, read as `t("client.terms.title")`.

## The rules (strict, and the same for every screen)

- The file name is lower case letters, digits and hyphens, then `.en.json` (`settings-plans.en.json`).
  The folder is `ss-client`, `ss-entrepreneur` or `ss-admin`. Anything else fails with `bad locale file name` or `unknown locale folder`.
- Two files with the same prefix fail with `duplicate locale file: client.terms`. This also catches names that differ
  only by letter case, and a prefix that `en.json` already owns.
- A file is a JSON object. Every leaf is a string (groups may nest). No arrays: use a key per line.
- `{name}` placeholders are filled by `t(key, { name })`. A missing value throws.
- An unknown key throws `missing translation: <key>`. There is no fallback text.
- All of this fails when the catalogue loads (the app, the harness or the test does not start), never as a blank label.

## What a screen may read (R42)

A screen reads only the keys of its **own** file (`Terms.tsx` reads `client.terms.*`, `AddLead.tsx` reads
`admin.add-lead.*`: the file name in kebab case) and its surface's shared file (`client.common.*` from
`ss-client/common.en.json`, `entrepreneur.common.*`, `admin.common.*`). The source scan (`tools/pixel/ss-screen-rules.mjs`, run by each app's
screen tests) fails on any other key in a screen: another screen's file, the other surface (`admin.*` in a client
screen), or the old global `en.json`. A client screen's key must be a literal (or a template such as
``t(`client.terms.points.${id}`)`` whose literal start names the file). The first desktop screens still read un-prefixed
`ss-admin/legacy.en.json` keys; the desktop test runs the scan with `legacyKeys: true` until each moves to its own file.
Library components (`packages/ui`) read `en.json`: that is what the shared file is for.
The only use of `t` is a direct call, `t("literal")`: the scan refuses every other reference (`.map(t)`, `(0, t)(k)`, `t.call/apply/bind`, `[t][0]`,
`cond ? t : t`, `t as Fn`, `t?.(k)`, `x.t`, a parameter named `t`). It also refuses an alias of `t` (`import { t as tr }`, `const { t: tr } = ...`, `const tr = t`) and any import from
`@signal-story/i18n` other than `{ t }`, and reads every spelling of the call (`t (`, `t?.(`, `i18n.t(`).

## How the files are found

`src/catalogue.ts` holds the rules (`buildCatalogue`). `#locale-files` (see `imports` in `package.json`) is the list of
files, picked by condition:

| Where | File | Holds |
| --- | --- | --- |
| Node (tests, scripts) | `src/files.node.ts` | every `ss-*` folder, read from disk |
| Vite with condition `ss-client` (`portals/client/vite.config.ts`) | `src/files.client.ts` | `ss-client` only |
| Vite with condition `ss-entrepreneur` (`portals/entrepreneur/vite.config.ts`) | `src/files.entrepreneur.ts` | `ss-entrepreneur` only |
| Vite with condition `ss-admin` (`desktop/vite.config.ts`, `desktop/vite.ss-harness.config.ts`) | `src/files.admin.ts` | `ss-admin` only (including `legacy.en.json`) |
| Vite, no surface (the component gallery) | `src/files.vite.ts` | every `ss-*` folder |

So no admin string (every value of every `ss-admin` file, checked one by one) is in the client portal bundle and no client string is in
the desktop bundle (tests: `portals/client/tests/unit/bundle.test.ts`, `desktop/src/ss/harness/bundle.test.mjs`). The client test builds with the production config (minified)
and reads every output, chunks and assets (`assetsInlineLimit: 0`, so a small JSON or SVG is an output file, not a `data:` URI); a value of 20 or more characters is matched as a substring, a shorter one as a whole quoted literal.
A short admin value is skipped only when `packages/ui/src` or third-party code (`node_modules`: react, the router) also writes it as a whole literal; a client screen never earns that skip. The key names of the `ss-client` files are allowed too (a screen writes its own ids, such as the Terms point id `posts`). A new app that ships strings sets its
own condition the same way. Adding a file needs no list to edit.

### Documented residuals (R68)

The tests guard against accidental bundling of admin copy. Deliberate obfuscation inside client source is outside that threat model and is not
caught, with no code change planned:

- Splitting a value so no part is long enough to match, such as `["a", "b"].join("")`.
- A quote inside a regex literal (`/"/`) hides the rest of that line from the string scan of `tools/pixel/ss-screen-rules.mjs` (it reads a quote as the start of a string that ends at the line end), so a
  direct-call-only `t` reference on the same line can slip past. The bundle test is the backstop.

## Commands

`pnpm -C packages/i18n test` and `pnpm -C packages/i18n typecheck`.

After a `git merge origin/develop` that conflicts in `locales/en.json` (develop adds screen strings there): `git checkout --ours packages/i18n/locales/en.json`, then `./bin/node packages/i18n/scripts/merge-develop-strings.mjs <last-merged-develop-sha> origin/develop`. It moves develop's new strings into the ss-admin files unchanged, aborts on two values for one key or a new library key, and checks that nothing is missing (the header of the script has the steps).
