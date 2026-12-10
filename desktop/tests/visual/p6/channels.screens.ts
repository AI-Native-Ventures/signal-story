// The Channels screen's board (Phase 6, P6-T03). One line per board, sorted by key.
import type { P6Part } from "../screens.p6.ts";

// biome-ignore format: one line per board, read as text by scripts/ss-registry.mjs
export const SCREENS: P6Part = {
  "admin/Channels": () => import("../../../src/ss/channels/ChannelsScreen.tsx").then((m) => m.ChannelsScreen),
};
