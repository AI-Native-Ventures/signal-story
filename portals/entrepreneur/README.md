# Entrepreneur portal

The phone app a Signal Story entrepreneur uses: Vite, React 19, TanStack Router, `@signal-story/ui` only, light only, 390
wide. It shares `packages/portal-core` (API client, event stream hook) with the client portal and is built the same way
as `portals/client`.

Routes are not wired yet: the wiring tasks (P5-T43 and P5-T44) add each screen's `src/screens/<Name>.route.ts` with its data
hook. Until then the app is the guarded frame (`src/app/router.tsx`) and every screen is built and checked in the harness.

## The app frame

| File | What it does |
| --- | --- |
| `src/app/api.ts` | `teamApi.get/post/put/patch(path)`: `packages/portal-core`'s `portalApi` under `/api/ss/team`. A failure is an `ApiError { status, code }` (`code` is the server's `error` word). A 401 (not from `/auth/*`) runs the signed-out handler; a 403 only throws |
| `src/app/session.tsx` | `useSession()` over `GET /api/ss/team/me`: `{ status: "unknown" \| "signedIn" \| "signedOut", session }` with `id, name, status, nextStep, language` (and `needsSignature, notifyWhatsapp, tipsSeen`). `handleSignedOut` clears it and goes to `/sign-in` |
| `src/app/guards.ts` | `allowedFor(nextStep)` and `redirectFor(nextStep \| null, path)`: which pages a step may open, and where the rest go. The page lists are data at the top of the file: a screen task adds its prefix to the step that may open it |
| `src/app/app.tsx` | `createPortalApp({ routes, history? })`: the one place the app is put together (session store, router, signed-out handler, page language). `main.tsx` and the tests both call it |
| `src/app/router.tsx` | One guard on the root route: ask the session, redirect to the page of the step. Takes the screens' routes as factories |
| `src/app/pages.tsx` | The load error (with a retry) and the not found page, drawn with library components; strings `entrepreneur.common.*` |
| `src/app/routes.ts` | Finds every `src/screens/*.route.ts` by glob (its default export is `(root) => createRoute(...)`) |
| `src/app/i18n.ts` | `<html lang>` from the person's language; `createPortalApp` applies it whenever the session is known |

## Add a screen

1. `src/screens/X.vm.ts`: `export type XVm = { ... }` (plain data).
2. `src/screens/X.tsx`: `export function XScreen({ vm }: { vm: XVm })`. Library components first, then tokens
   (`var(--ss-...)`). `pnpm test` refuses `className`, Tailwind, imports other than react, `@signal-story/ui`,
   `@signal-story/i18n` and local files, literal colours and literal type, radius and shadow values (the same scan as the desktop
   and the client portal: `tools/pixel/ss-screen-rules.mjs`). Strings go through `t("entrepreneur.<file>.<key>")`.
3. `packages/i18n/locales/ss-entrepreneur/<file>.en.json`: the strings. One new file per screen, never an edit to a shared
   JSON (the `.gitkeep` beside them is not a locale file). Rules and errors: `packages/i18n/README.md`.
4. `ui-refs/fixtures/entrepreneur/<Board>.json`: the VM itself, from the board's sample data. A board that also needs API
   answers for the fixture server (`tools/portal-fixtures`) adds keys written `"METHOD path?query"` beside the VM
   (the harness ignores them, the server serves only them).
5. One line in `harness/registry.ts`, keeping it sorted:
   `"entrepreneur/Calls": () => import("../src/screens/Calls.tsx").then((m) => m.CallsScreen),`
   One screen can serve several boards (one fixture and one line per board).
6. `SS_ENTREPRENEUR_PORT=<your port> pnpm -C portals/entrepreneur test:screens --grep Calls`. It renders the screen at 390 x
   844, crops the board from `ui-refs/html/entrepreneur` in the same Chromium and checks pixels at 0.1% plus exact copy (the
   visible words of board and screen must be equal). Diffs: `test-results/diffs/`. The check is shared with the desktop
   and the client portal (`tools/pixel/ss-check-screen.ts`); a looser limit needs a named entry with a reason in `PINNED`
   of `tests/visual/entrepreneur-screens.spec.ts`.
7. Behaviour a picture cannot show (clicks, callbacks, changed view models) gets a DOM test beside the screen,
   `src/screens/X.test.tsx` (jsdom and Testing Library, run by `pnpm test`).
8. A screen's route is not part of the screen task (wiring does it): `src/screens/X.route.ts` is exempt from the screen scan.

## Commands

- `pnpm -C portals/entrepreneur test`: unit and DOM tests (guards, api, session, router, registry, string bundle).
  `typecheck`, `build`.
- `pnpm -C portals/entrepreneur test:screens [--grep Board]`: the pixel and copy check of every registered screen, and the
  harness's own self-test (`tests/visual/harness.spec.ts`: a screen against its own board differs by 0 pixels, one button
  moved 2px fails and writes a diff image).
- Look at one: `pnpm -C portals/entrepreneur dev`, then open `http://127.0.0.1:5644/harness/?screen=entrepreneur/Calls`
  (no `screen` lists every registered screen). Port 5644 is this app's alone; `SS_ENTREPRENEUR_PORT` moves the screen
  check's server (a second run on one machine must not reuse someone else's).
- Fixture server: `SS_FIXTURES=1 node tools/portal-fixtures/server.mjs Calls` answers `/api/ss/team/*` from
  `ui-refs/fixtures/entrepreneur/Calls.json`; without `SS_FIXTURES=1` it exits.
