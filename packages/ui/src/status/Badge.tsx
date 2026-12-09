import type { ReactNode } from "react";

/** One colour pair per meaning. Info is the single teal pair (disagreement 14). */
export type BadgeTone = "success" | "neutral" | "attention" | "info" | "danger";

export type BadgeProps = {
  tone: BadgeTone;
  /** "small" is the 12px badge drawn on photo cards ("Fits us now"). */
  size?: "default" | "small";
  /** White fill with the tone's text colour, for badges that sit on a tinted card. */
  onWhite?: boolean;
  /**
   * Inline: the badge is part of the line of text it sits in, as the boards draw it in table cells and rows. Its tint
   * reaches 3px above and below the text but adds nothing to the line, so the row keeps its height. Without it the badge is
   * a box and makes the line as tall as the box. Use it for a badge beside text, never for one that is laid out on its own.
   * Inline drops the badge's flex layout, so the gap between a spinner and the word goes with it: a badge that
   * shows the loading ring (Checking) must not be inline.
   */
  inline?: boolean;
  /** The label. The text carries the meaning, the colour only backs it up. */
  children: ReactNode;
};

/** A short status label in a colour pair. Plain text, no role: it is read in place with the row around it. */
export function Badge({ tone, size = "default", onWhite = false, inline = false, children }: BadgeProps) {
  return (
    <span
      className="ss-badge"
      data-tone={tone}
      data-size={size === "small" ? "small" : undefined}
      data-surface={onWhite ? "white" : undefined}
      data-inline={inline ? "true" : undefined}
    >
      {children}
    </span>
  );
}
