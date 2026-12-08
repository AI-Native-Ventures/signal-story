import type { JSX } from "react";

/** Where a story's reference lives: one element on a board in ui-refs/html (see tools/pixel/crop-ref.mjs). */
export type StoryRef = {
  surface: "admin" | "client" | "entrepreneur";
  board: string;
  selector: string;
  nth?: number;
  /**
   * For a board element whose width depends on a sibling's text (a search box that fills the space its toggle leaves):
   * the visual test pins the board element to the story's width, in the throwaway page only, so both sides have one width
   * on every platform. See cropRef.
   */
  pinWidth?: boolean;
};

export type Story = {
  /** Unique, URL-safe. The gallery shows it at `/#<id>`. */
  id: string;
  /** Admin boards are 1440 wide, phone boards 390 x 844. Sets the browser viewport in tests. */
  surface: "admin" | "phone";
  /** Width in px of the board element this story matches. `[data-story]` is exactly this wide so text wraps as on the board. */
  width: number;
  /** Colour behind the story: the board's colour at that spot. */
  background: string;
  render: () => JSX.Element;
  /** Board element to compare against. Stories without one are for looking at only. */
  ref?: StoryRef;
  /** Has focusable controls: the focus test tabs to it and the screenshot must change. */
  interactive?: boolean;
  /** Shows the disabled state: tests click it and expect no handler to fire. */
  disabled?: boolean;
};
