# Signal Story screens

A screen is a pure component fed by a view model: `XScreen({ vm })`. It is built and pixel-checked against its design
board in the browser, on fixture data, before any server exists.

## Add a screen

1. `src/ss/screens/X.vm.ts`: `export type XVm = { ... }` (plain data).
2. `src/ss/screens/X.tsx`: `export function XScreen({ vm }: { vm: XVm })`. Library components first, then tokens
   (`var(--ss-...)`). `pnpm -C desktop test` (`tools/pixel/ss-screen-rules.mjs`) refuses: `className`, Tailwind, imports
   other than react, `@signal-story/ui`, `@signal-story/i18n` and local files, literal colours (hex, rgb, hsl, named),
   and literal font-size, weight, line-height, letter-spacing, radius, shadow (use the `--ss-type-*`, `--ss-radius-*`
   tokens). Allowed: plain `div`/`main`/`section`/`form` and literal layout sizes (width, gap, padding, margin, top,
   left) where the board has no token. Strings through `t("key")` (keys in `packages/i18n/locales/ss-admin/legacy.en.json` for the first screens, sorted; a new screen adds its own file, see `packages/i18n/README.md`).
3. `ui-refs/fixtures/<surface>/<Board>.json`: the VM itself (a JSON object), from the board's sample data.
4. One line in `src/ss/harness/screens.ts`, keeping the list sorted:
   `"admin/Home": () => import("../screens/Home.tsx").then((m) => m.HomeScreen),`
   One screen can serve several boards (one fixture and one line per board, as SignIn does for its three states).
5. Check it: `pnpm -C desktop test:screens --grep Home`. It renders the screen at the surface's width (admin 1440, phone
   390), crops the board from `ui-refs/html` in the same Chromium and checks pixels at 0.1% (the spec says 0.5%; a
   looser limit needs a named entry with a reason in `PINNED` in the spec) plus exact copy: the visible text of board
   and screen (whitespace collapsed, placeholders included) must be equal; a failure lists missing and extra words.
   Pixel diffs: `desktop/test-results/ss-screens/diffs/`.
6. Behaviour (click, tick, type, keyboard, callbacks) lives in a spec beside the screen, `src/ss/screens/X.spec.ts`.
   `pnpm -C desktop test:screens` collects `src/ss/screens/**/*.spec.ts` with the board checks (one `testMatch` in
   `playwright.screens.config.ts`).

## Commands

- `pnpm -C desktop test:screens`: every registered screen. `--changed`: only screens whose file, fixture or board
  changed against `origin/develop` (library, i18n, harness or pixel tools changes run all). `SS_SCREENS=admin/Home` picks.
- Look at one: `pnpm -C desktop exec vite --config vite.ss-harness.config.ts`, then open
  `http://127.0.0.1:5611/ss-harness.html?screen=admin/SignIn` (no `screen` lists every registered screen).
- `pnpm -C desktop test` includes `screens.test.mjs` (every entry has a fixture, board and screen file, and every
  screen passes the scan). CI runs `test:screens` on PRs that touch screens, `ui-refs`, `packages/ui` or i18n.

## Notes

- The pixel and copy check itself is shared with the phone portals: `tools/pixel/ss-check-screen.ts` (with `ss-screen-checks.ts`, `ss-copy.mjs`,
  `ss-limits.mjs` and the source scan `ss-screen-rules.mjs`). Change it there, never copy it into a harness.

- A board whose screen is not its first `body > div`: add `"admin/X": { selector: "..." }` to `REF_SELECTORS`.
- A screen that draws only PART of a board (a crop, such as the Test mode panel's banner and block from
  `admin/AgentsControl`) gets its own key per part, with its own fixture, and a `REF_SELECTORS` entry:
  `"admin/AgentsControlBanner": { board: "AgentsControl", selector: "<board element>", shot: '[data-crop="banner"]' }`.
  `board` is the board file in the same surface folder, `selector` the element to crop from it, and `shot` the element
  of your screen to compare (give it a `data-crop` attribute). Copy and pixels are both checked on those two elements.
  The key-to-board rule is `boardOf` in `scripts/ss-board.mjs` (the spec, the registry test and `--changed` all use it),
  so a change to the board file also reruns every crop of it.
- The harness loads only the library's CSS. If a screen needs a style the library lacks, add a component to
  `packages/ui` (with its story), not CSS here.
- Use the library for what it draws: `Notice`, `Table` and `AdminShell` as they are, never a local copy. The copy check
  ignores text that is visually hidden (the standard sr-only pattern: out of the flow, 1px, clipped), found from computed
  style, so the lead word of a `Notice` ("Heads up:") and the header text of a `Table` with `hideHeader` are not copy.
  The board side is read as it is. Hidden text is for screen readers and stays in the screen.
- The page is as high as the board: each screen is drawn in a viewport of the surface's width (admin 1440, phone 390) and the board's own height (the size of
  the element the board draws, read from the board itself), so an `AdminShell` frame (`min-height: 100vh`) is as tall as
  a board of any height (880, 784, 1100). Do not drop `AdminShell` or add a height to make a short board fit.
- The harness's own tests (`tests/visual/ss-harness.browser.spec.ts`) draw fixture screens from
  `src/ss/harness/fixture-screens.tsx` (`?screen=fixture/<Name>`, not in the registry) against fixture boards.
- The board is the truth, quirks included: `admin/SignIn` is 784 tall, not the manifest's 720, so the screen is.
