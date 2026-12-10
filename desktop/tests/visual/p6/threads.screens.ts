// The Threads waiting for you board (Phase 6, P6-T04). One line per board, sorted by key.
import type { P6Part } from "../screens.p6.ts";

// biome-ignore format: one line per board, read as text by scripts/ss-registry.mjs
export const SCREENS: P6Part = {
  "admin/Threads": () => import("../../../src/ss/channels/threads/ThreadsScreen.tsx").then((m) => m.ThreadsScreen),
};
