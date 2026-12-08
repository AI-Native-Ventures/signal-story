import type { ReactNode } from "react";

export type HairlineRowProps = {
  /** Sets the padding above and below: admin 10, phone 12. */
  surface: "admin" | "phone";
  /** Cross axis alignment. Defaults to centred. */
  align?: "center" | "start";
  /** Main axis: `between` pushes the first and last child to the two ends (a label and its value). Defaults to between. */
  justify?: "between" | "start";
  /** Lets the children wrap onto a second line when they do not fit. */
  wrap?: boolean;
  /** Draws the hairline under the row. The last row of a list leaves it off. Defaults to true. */
  ruled?: boolean;
  /** `li` when the row is an item of a list (the parent is then a `ul` or `ol`). */
  as?: "div" | "li";
  children: ReactNode;
};

/**
 * The hairline list row every admin card and phone list is made of: a flex row with 12 between its children and a
 * 1px rule under it. It owns the box only; what goes inside (text, a value, a link, a badge) is the caller's.
 */
export function HairlineRow({
  surface,
  align = "center",
  justify = "between",
  wrap = false,
  ruled = true,
  as = "div",
  children,
}: HairlineRowProps) {
  const Tag = as;
  return (
    <Tag
      className="ss-hairline-row"
      data-surface={surface}
      data-align={align}
      data-justify={justify}
      data-wrap={wrap ? "true" : undefined}
      data-ruled={ruled ? "true" : undefined}
    >
      {children}
    </Tag>
  );
}
