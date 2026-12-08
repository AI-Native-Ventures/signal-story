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

export function Cell({
  height,
  width = CELL_WIDTH,
  children,
}: {
  height: number;
  width?: number;
  children: ReactNode;
}) {
  return (
    <div
      style={{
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
      <Cell height={a.height}>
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
  /**
   * Width of the board element when its width does not depend on text (a fixed size, or the page width minus
   * padding). With `fit` it is instead the width of the area the element sits in, and the element sizes itself.
   */
  width: number;
  /**
   * The board element is as wide as its own text (a toggle, chip, pill or trigger in a flex row). The wrapper
   * then shrinks to the control, so both sides measure the same text on any platform; never pin a width that was
   * measured on one machine.
   */
  fit?: boolean;
  /** Colour behind the element on the board. */
  background: string;
  /** Has focusable controls: the focus test tabs to the first one and the screenshot must change. */
  interactive?: boolean;
  /** The board parent stretches the element to this height (the Leads track is stretched to 50 by its row). */
  stretchTo?: number;
  render: () => ReactNode;
};

/**
 * One story per variant: the control as a real screen draws it, compared with that element on its board.
 * The wrapper is as wide as the board element (with `fit`, as wide as the control's own content); the crop puts
 * both at the page origin.
 */
export function variantStory(a: VariantStoryArgs): Story {
  return {
    id: a.id,
    surface: a.surface,
    width: a.width,
    background: a.background,
    render: () => (
      <div
        style={{
          display: "flex",
          alignItems: a.stretchTo ? "stretch" : "flex-start",
          width: a.fit ? "fit-content" : a.width,
          height: a.stretchTo,
        }}
      >
        {a.render()}
      </div>
    ),
    ref: { surface: a.board, board: a.page, selector: a.selector, ...(a.nth ? { nth: a.nth } : {}) },
    ...(a.interactive ? { interactive: true } : {}),
  };
}
