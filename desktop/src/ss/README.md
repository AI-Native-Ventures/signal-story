# Signal Story screens

A screen is a pure component fed by a view model: `XScreen({ vm })`. It is built and pixel-checked against its design
board in the browser, on fixture data, before any server exists.

## Add a screen

1. `src/ss/screens/X.vm.ts`: `export type XVm = { ... }` (plain data, no functions needed to draw it).
2. `src/ss/screens/X.tsx`: `export function XScreen({ vm }: { vm: XVm })`. Use only `@signal-story/ui` components and
   tokens (`var(--ss-...)`), no `className`, no Tailwind, no Colony component. Every string through `t("key")` from
   `@signal-story/i18n` (add the keys to `packages/i18n/locales/en.json`, sorted). Light theme only. No em-dashes.
3. `ui-refs/fixtures/<surface>/<Board>.json`: the VM itself (a JSON object), from the board's sample data.
4. One line in `src/ss/harness/screens.ts`, keeping the list sorted:
   `"admin/Home": () => import("../screens/Home.tsx").then((m) => m.HomeScreen),`
   One screen can serve several boards (one fixture and one line per board, as SignIn does for its three states).
5. Check it: `pnpm -C desktop test:screens --grep Home`. It renders the screen at the board's width (admin 1440, phone
   390), crops the board from `ui-refs/html` in the same Chromium, and checks pixels at 0.5% (`tools/pixel`) plus exact
   copy: the visible text of board and screen (whitespace collapsed, field placeholders included) must be equal, and a
   failure lists the missing and extra words. Pixel diffs are in `desktop/test-results/ss-screens/diffs/`.

## Look at it

`pnpm -C desktop exec vite --config vite.ss-harness.config.ts` then open
`http://127.0.0.1:5611/ss-harness.html?screen=admin/SignIn` (no `screen` lists every registered screen).

## Commands

- `pnpm -C desktop test:screens`: every registered screen.
- `pnpm -C desktop test:screens --changed`: only screens whose file, fixture or board changed against `origin/develop`
  (a change to the library, i18n, harness or pixel tools runs all). `SS_SCREENS=admin/Home,admin/Agents` picks by hand.
- `pnpm -C desktop test`: includes `screens.test.mjs`, which fails if an entry has no fixture, board or screen file,
  or if a screen imports anything but react, `@signal-story/ui`, `@signal-story/i18n` and its own folder.

## Notes

- A board whose screen is not its first `body > div`: add `"admin/X": { selector: "..." }` to `REF_SELECTORS`.
- The harness loads only the library's CSS. If a screen needs a style the library lacks, add a component to
  `packages/ui` (with its story), not CSS here.
- The board is the truth, quirks included: `admin/SignIn` is 784 tall, not the manifest's 720, so the screen is.
