// The New channel board (Phase 6, P6-T05). One line per board, sorted by key.
import type { P6Part } from "../screens.p6.ts";

// biome-ignore format: one line per board, read as text by scripts/ss-registry.mjs
export const SCREENS: P6Part = {
  "admin/ChannelNew": () => import("../../../src/ss/channels/new/NewChannelScreen.tsx").then((m) => m.NewChannelScreen),
};
