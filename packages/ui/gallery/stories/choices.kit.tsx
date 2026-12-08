import type { ReactNode } from "react";
import type { ForcedState } from "../../src/choices/shared.ts";
import type { Story, StoryRef } from "../types.ts";

/** The states drawn on the Component states boards, in board order. */
export type CellState = "default" | "hover" | "focus" | "pressed" | "selected" | "disabled" | "error" | "loading";

/** hover, focus and pressed are drawn through the component's story-only `forcedState` prop. */
export function forced(state: CellState): ForcedState | undefined {
  return state === "hover" || state === "focus" || state === "pressed" ? state : undefined;
}

type CallLog = { __ssCalls?: string[] };

/**
 * A handler that writes the story id to `window.__ssCalls`. The disabled stories use it: the interaction test
 * clicks the control and presses Space, then expects the log to be empty.
 */
export function record(id: string): (...args: unknown[]) => void {
  return () => {
    const log = window as unknown as CallLog;
    log.__ssCalls = [...(log.__ssCalls ?? []), id];
  };
}

/** Every state cell on the boards is this box: 6 px of padding, content stacked from the top left. */
export const CELL_WIDTH = 159.75;

/**
 * The board lays the state columns out on a grid of 159.75 px cells, so every column starts a fraction of a
 * pixel in (0, .75, .5, .25 ...). Chrome rasterises edges and text relative to that offset, so a story only
 * matches the board pixel for pixel when it starts at the same fraction. Columns are the same on every board.
 */
const COLUMN_OFFSET: Record<string, number> = {
  default: 0,
  hover: 0.75,
  focus: 0.5,
  pressed: 0.25,
  selected: 0,
  disabled: 0.75,
  error: 0.5,
  loading: 0.25,
};

export function Cell({
  height,
  width = CELL_WIDTH,
  state = "default",
  children,
}: {
  height: number;
  width?: number;
  state?: string;
  children: ReactNode;
}) {
  return (
    <div
      style={{
        marginLeft: COLUMN_OFFSET[state] ?? 0,
        boxSizing: "border-box",
        width,
        height,
        padding: "var(--ss-space-6)",
        minWidth: 0,
        display: "flex",
        flexDirection: "column",
        alignItems: "flex-start",
      }}
    >
      {children}
    </div>
  );
}

type CellStoryArgs = {
  id: string;
  surface: "admin" | "phone";
  /** The board the cell is on. */
  board: StoryRef["surface"];
  /** `data-cid` on the board, for example `admin.switch`. */
  cid: string;
  state: string;
  height: number;
  /** The control sits inside its own wrapper on the board (a segmented track): the cell is one level further up. */
  nested?: boolean;
  /** Background of the cell on the board. */
  background?: string;
  render: () => ReactNode;
  disabled?: boolean;
};

/**
 * One story per approved state. The reference is the whole state cell, not just the control, so the hover
 * halo, the focus ring and the error message are compared too (an element screenshot would cut them off).
 */
export function cellStory(a: CellStoryArgs): Story {
  const target = `[data-cid="${a.cid}"][data-state="${a.state}"]`;
  return {
    id: a.id,
    surface: a.surface,
    width: CELL_WIDTH,
    background: a.background ?? "#FFFFFF",
    render: () => (
      <Cell height={a.height} state={a.state}>
        {a.render()}
      </Cell>
    ),
    ref: {
      surface: a.board,
      board: "ComponentStates",
      selector: a.nested ? `div:has(> div > ${target})` : `div:has(> ${target})`,
    },
    interactive: a.state === "default",
    disabled: a.disabled ?? a.state === "disabled",
  };
}

type VariantStoryArgs = {
  id: string;
  surface: "admin" | "phone";
  board: StoryRef["surface"];
  /** The board page the element is on (ui-refs/html/<board>/<page>.html). */
  page: string;
  selector: string;
  nth?: number;
  /** Width of the board element. */
  width: number;
  /** Colour behind the element on the board. */
  background: string;
  /** Fraction of a pixel the element starts in on the board (see COLUMN_OFFSET). */
  fx?: number;
  render: () => ReactNode;
};

/**
 * One story per variant: the control as a real screen draws it, compared with that element on its board.
 * The wrapper puts the control at the board's sub-pixel position and is as wide as the board element.
 */
export function variantStory(a: VariantStoryArgs): Story {
  return {
    id: a.id,
    surface: a.surface,
    width: a.width,
    background: a.background,
    render: () => (
      <div style={{ display: "flex", alignItems: "flex-start", width: a.width, marginLeft: a.fx ?? 0 }}>
        {a.render()}
      </div>
    ),
    ref: { surface: a.board, board: a.page, selector: a.selector, ...(a.nth ? { nth: a.nth } : {}) },
  };
}
