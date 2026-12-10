# Signal Story

Signal Story is the platform that runs a business selling small South African businesses a website and social posts for a monthly fee. Seven AI agents do the work, and people step in only for approvals and exceptions. Three kinds of users each get their own app: admins (a desktop app), entrepreneurs (a phone web app for independent closers) and clients (a phone web app for business owners).

## Status

Early build.

- Phase 0 (design lock) is done. The component library in `packages/ui` matches the design boards pixel for pixel: every story that has a board is compared with it and must differ by 0.5% of pixels or less. Every interactive component has focus, disabled and loading tests.
- Phase 1 (the real screens) is next.
- Much of the tree is still inherited Colony code that is being stripped or adapted. Most of the folders you see are not Signal Story work yet.

## Repo map

Where Signal Story's own work lives today:

- `packages/ui`: the component library, its design tokens, and the gallery that shows every story.
- `packages/i18n`: translated strings used by the library.
- `ui-refs`: the approved design boards, stored as static HTML, with a manifest of their checksums.
- `tools/pixel`: compares a render with a board (pixelmatch) and captures proof images.
- `tools/refs`: renders the boards to reference images and checks the manifest.
- `tools/proof`: builds the data for the Phase 0 proof page from a capture run.
- `tools/ci`: checks recent CI run times against the time budget.
- `site/public/discovery/covers/v1`: the 1,840 cover pictures kept from Colony's site, for the discovery work in Phase 2.

The other top-level folders (`desktop`, `crates`, `migrations`, `docs` and so on) come from Colony. The first cut removed the Colony phone app (`mobile`), the browser clients (`web`, `admin-web`), the benchmarks (`benchmarks`, `perf`), the marketing site (`site`, except the cover pictures above), the per-agent tool folders (`.agents`, `.codex`, `.goose`) and the Helm charts under `deploy`. `deploy` now holds only the Docker Compose and Fly files.

The first Rust cut removed Colony crates Signal Story does not use: the relay mesh, the push gateway, voice, the Kubernetes backend, the git credential and signing helpers, `ifc-core`, `buzz-conformance` and the `examples` folder. The huddle code is gone too, in the desktop Rust app and in the relay (event validation, database link lookups). `buzz-deletion` and `buzz-admin` stay for now and are trimmed later.

The first desktop cut removed these Colony features from `desktop/src/features`: the map shell, community switching and hosting (the single relay connection stays), company hiring screens, credits, moderation, pins, presence and status editing, the terminal, GIFs, custom emoji, identity and local archives, account claiming, and the design studio. Desktop tabs and CI no longer target Linux. The Phase 2 discovery folder (`desktop/src/features/discovery`) was left untouched, so a few small modules it imports stay where they were.

## Develop

You need Node 24.15.0 and pnpm 11.4.0. The repo pins both in `bin/`, so `./bin/node` and `./bin/pnpm` work with nothing installed. A system Node and pnpm at those versions also work.

```sh
./bin/pnpm install --frozen-lockfile --filter @signal-story/ui... --filter @signal-story/i18n...

# Open the gallery at http://127.0.0.1:4173/
./bin/pnpm -C packages/ui gallery

# Unit tests, i18n tests and typecheck
./bin/pnpm -C packages/ui test
./bin/pnpm -C packages/i18n test
./bin/pnpm -C packages/ui typecheck

# Pixel and interaction suite (needs Playwright Chromium)
./bin/pnpm -C packages/ui exec playwright install chromium --only-shell
./bin/pnpm -C packages/ui test:visual
./bin/pnpm -C packages/ui test:visual --changed    # only stories you touched

# Check that the design tokens are up to date (build:tokens without --check rewrites them)
./bin/pnpm -C packages/ui build:tokens --check

# Tools tests and the board manifest check
./bin/node --test "tools/**/*.test.mjs"
./bin/node tools/refs/check-manifest.mjs
```

## CI

A pull request runs the checks for the folders it touches: the board manifest check, unit and i18n tests and typecheck, the pixel suite split across up to four parallel shards (only the stories a change affects), and the tools tests. One `ci` job gates the merge. The budget is 10 minutes: `tools/ci/ci-time.mjs` reads recent pull request runs and fails when the 90th percentile goes over it.

## Licence

Copyright 2026 AI Native Ventures. All rights reserved.

The source code in this repository is published for viewing only. No permission is granted to use, copy, modify, merge, publish, distribute, sublicense, or sell any part of it, or to create derivative works, without prior written permission from AI Native Ventures. See `LICENSE`.

Files derived from Colony and Buzz (by Block, Inc.) remain under the Apache License 2.0, as stated in `LICENSE-APACHE` and `NOTICE`. That applies to those files only, and this notice does not restrict the rights that license grants for them.
