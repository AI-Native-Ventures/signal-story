import { Icon, type IconName } from "../../src/icons/Icon.tsx";
import type { Story } from "../types.ts";

// Colours are board colours (inventory 6.2): idle nav #4B4B54, active #0B0B0E, tick in a success circle #2F5A1F.
const MUTED = "#4B4B54";
const INK = "#0B0B0E";
const SUCCESS = "#2F5A1F";

type IconStoryArgs = {
  id: string;
  name: IconName;
  size: number;
  color: string;
  /** The board colour behind the icon. */
  background: string;
  surface: "admin" | "phone";
  ref: NonNullable<Story["ref"]>;
};

function iconStory({ id, name, size, color, background, surface, ref }: IconStoryArgs): Story {
  return {
    id,
    surface,
    width: size,
    background,
    render: () => (
      <span style={{ color, display: "flex" }}>
        <Icon name={name} size={size} />
      </span>
    ),
    ref,
  };
}

const svgWith = (width: number, inner: string) => `svg[width="${width}"]:has(> ${inner})`;

export const stories: Story[] = [
  // Done step on the admin first-run board: 14px tick in a 22px success-tint circle.
  iconStory({
    id: "icon-tick-14",
    name: "check",
    size: 14,
    color: SUCCESS,
    background: "#EAF6E3",
    surface: "admin",
    ref: {
      surface: "admin",
      board: "FirstRun",
      selector: svgWith(14, 'path[d="M5 12.5l4.5 4.5L19 7.5"]'),
    },
  }),
  // Row disclosure arrow on the client home board.
  iconStory({
    id: "icon-chevron-right-20",
    name: "chevron-right",
    size: 20,
    color: MUTED,
    background: "#FFFFFF",
    surface: "phone",
    ref: {
      surface: "client",
      board: "Home",
      selector: svgWith(20, 'path[d="M9 6l6 6-6 6"]'),
    },
  }),
  // Back arrow in the phone top bar.
  iconStory({
    id: "icon-back-22",
    name: "chevron-left",
    size: 22,
    color: INK,
    background: "#FFFFFF",
    surface: "phone",
    ref: {
      surface: "client",
      board: "Cancel",
      selector: svgWith(22, 'path[d="M15 6l-6 6 6 6"]'),
    },
  }),
  // Admin nav "Home", active item on the accent tint.
  iconStory({
    id: "icon-home-20",
    name: "home",
    size: 20,
    color: INK,
    background: "#FFF1E7",
    surface: "admin",
    ref: {
      surface: "admin",
      board: "Main",
      selector: svgWith(20, 'path[d="M4 11l8-7 8 7v9h-5v-6H9v6H4z"]'),
    },
  }),
  // Admin nav "Lead discovery", idle item.
  iconStory({
    id: "icon-search-20",
    name: "search",
    size: 20,
    color: MUTED,
    background: "#FFFFFF",
    surface: "admin",
    ref: {
      surface: "admin",
      board: "Main",
      selector: svgWith(20, 'circle + path[d="M16 16l4.5 4.5"]'),
    },
  }),
  // Admin nav "Clients", idle item (the one shared users drawing).
  iconStory({
    id: "icon-users-20",
    name: "users",
    size: 20,
    color: MUTED,
    background: "#FFFFFF",
    surface: "admin",
    ref: {
      surface: "admin",
      board: "Main",
      selector: svgWith(20, 'circle + path[d^="M3 20c0-3.5"]'),
    },
  }),
  // Record button on the entrepreneur Component states board: the 44px mic on the accent circle.
  iconStory({
    id: "icon-mic-44",
    name: "mic",
    size: 44,
    color: INK,
    background: "#FF6709",
    surface: "phone",
    ref: {
      surface: "entrepreneur",
      board: "ComponentStates",
      selector: svgWith(44, 'rect[x="9"]'),
    },
  }),
  // Round play button on the admin Component states board: the solid white triangle on the ink circle.
  iconStory({
    id: "icon-play-filled-18",
    name: "play-filled",
    size: 18,
    color: "#FFFFFF",
    background: INK,
    surface: "admin",
    ref: {
      surface: "admin",
      board: "ComponentStates",
      selector: 'svg[width="18"]:has(> path[d="M8 5v14l11-7z"])',
    },
  }),
  // Not drawn on any board: the pause glyph of the voice note player, derived from the play triangle (same solid style, same
  // 18 px, white on the ink circle). No ref; test/controls.spec.ts pins its drawing.
  {
    id: "icon-pause-filled-18",
    surface: "admin",
    width: 18,
    background: INK,
    render: () => (
      <span style={{ color: "#FFFFFF", display: "flex" }}>
        <Icon name="pause-filled" size={18} />
      </span>
    ),
  },
];
