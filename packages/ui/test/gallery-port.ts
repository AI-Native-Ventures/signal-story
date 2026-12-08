/**
 * The port the gallery is served on: `SS_GALLERY_PORT`, default 4173. Parallel runs (several worktrees on
 * one machine) set different ports so they do not reuse each other's Vite server.
 * Read by playwright.config.ts, vite.config.ts and test/helpers.ts; this is the only place that reads it.
 */
export const GALLERY_PORT = Number(process.env.SS_GALLERY_PORT ?? 4173);
