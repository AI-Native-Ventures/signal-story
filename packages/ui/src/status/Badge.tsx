import type { ReactNode } from "react";

/** One colour pair per meaning. Info is the single teal pair (disagreement 14). */
export type BadgeTone = "success" | "neutral" | "attention" | "info" | "danger";

export type BadgeProps = {
  tone: BadgeTone;
  /** "small" is the 12px badge drawn on photo cards ("Fits us now"). */
  size?: "default" | "small";
  /** White fill with the tone's text colour, for badges that sit on a tinted card. */
  onWhite?: boolean;
  /** The label. The text carries the meaning, the colour only backs it up. */
  children: ReactNode;
};

/** A short status label in a colour pair. Plain text, no role: it is read in place with the row around it. */
export function Badge({ tone, size = "default", onWhite = false, children }: BadgeProps) {
  return (
    <span
      className="ss-badge"
      data-tone={tone}
      data-size={size === "small" ? "small" : undefined}
      data-surface={onWhite ? "white" : undefined}
    >
      {children}
    </span>
  );
}
