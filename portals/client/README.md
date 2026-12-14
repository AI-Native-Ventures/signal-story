# Client portal

The phone app a business owner uses: Vite, React 19, TanStack Router, `@signal-story/ui` only, light only, 390 wide.
It shares `packages/portal-core` (API client, event stream hook) with the entrepreneur portal (Phase 5).

Routes are not wired yet: the wiring task (P3-T52) adds `src/app/routes.ts` and each screen's data hook. Until then
the app is the empty frame (`src/app/Shell.tsx`) and every screen is built and checked in the harness.

## Add a screen

1. `src/screens/X.vm.ts`: `export type XVm = { ... }` (plain data).
2. `src/screens/X.tsx`: `export function XScreen({ vm }: { vm: XVm })`. Library components first, then tokens
   (`var(--ss-...)`). `pnpm test` refuses `className`, Tailwind, imports other than react, `@signal-story/ui`,
   `@signal-story/i18n` and local files, literal colours and literal type, radius and shadow values (the same scan as
   the desktop: `tools/pixel/ss-screen-rules.mjs`). Strings go through `t("client.<file>.<key>")`.
3. `packages/i18n/locales/ss-client/<file>.en.json`: the strings. One new file per screen, never an edit to a shared
   JSON. Rules and errors: `packages/i18n/README.md`.
4. `ui-refs/fixtures/client/<Board>.json`: the VM itself, from the board's sample data.
5. One line in `harness/registry.ts`, keeping it sorted:
   `"client/Terms": () => import("../src/screens/Terms.tsx").then((m) => m.TermsScreen),`
   One screen can serve several boards (one fixture and one line per board).
6. `pnpm -C portals/client test:screens --grep Terms`. It renders the screen at 390 x 844, crops the board from
   `ui-refs/html/client` in the same Chromium and checks pixels at 0.1% plus exact copy (the visible words of board and
   screen must be equal). Diffs: `test-results/diffs/`. The check is shared with the desktop
   (`tools/pixel/ss-check-screen.ts`); a looser limit needs a named entry with a reason in `PINNED` of the spec.
7. Behaviour a picture cannot show (clicks, callbacks, changed view models) gets a DOM test beside the screen,
   `src/screens/X.test.tsx` (jsdom and Testing Library, run by `pnpm test`).

## Commands

- `pnpm -C portals/client test`: unit and DOM tests (registry, screens). `typecheck`, `build`.
- `pnpm -C portals/client test:screens [--grep Board]`: the pixel and copy check.
- Look at one: `pnpm -C portals/client dev`, then open `http://127.0.0.1:5643/harness/?screen=client/Terms`
  (no `screen` lists every registered screen). Port 5643 is this app's alone.
