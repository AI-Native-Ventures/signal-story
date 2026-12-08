import type { MouseEvent, ReactNode } from "react";

type HairlineRowCommon = {
  /** Sets the padding above and below: admin 10, phone 12. */
  surface: "admin" | "phone";
  /**
   * Admin only: the row draws no text size of its own and takes the page's 16, as the boards' rows do when their
   * children set their own sizes (225 of the 375 admin rows; the key and value rows set 15 and keep the default).
   */
  inheritText?: boolean;
  /** Padding above and below in px when it is not the surface's own: the admin link rows are drawn 12. */
  padding?: 10 | 12;
  /** `row`, or `column` for a title over its text (the quiz answers). Defaults to row. */
  direction?: "row" | "column";
  /**
   * Cross axis alignment. `stretch` is what a row draws when it sets none: children are as tall as the row.
   * Defaults to centred for a row and stretch for a column.
   */
  align?: "center" | "start" | "stretch";
  /** Main axis: `between` pushes the first and last child to the two ends (a label and its value). Defaults to between. Rows only. */
  justify?: "between" | "start";
  /** Space between the children in px: 12, the 14 of the admin Main rows and the phone photo rows, or the 2 of a column. Defaults to 12 for a row and 2 for a column. */
  gap?: 2 | 12 | 14;
  /** Lets the children wrap onto a second line when they do not fit. */
  wrap?: boolean;
  /** Draws the hairline under the row. The last row of a list leaves it off. Defaults to true. */
  ruled?: boolean;
  children: ReactNode;
};

export type HairlineRowProps =
  | (HairlineRowCommon & {
      /** `li` when the row is an item of a list (the parent is then a `ul` or `ol`). */
      as?: "div" | "li";
    })
  | (HairlineRowCommon & {
      /** The whole row is one link (a search hit, a payment, a week). Put no other link or button inside it. */
      as: "a";
      href: string;
      onClick?: (event: MouseEvent<HTMLAnchorElement>) => void;
    });

/**
 * The hairline list row every admin card and phone list is made of: a flex row with 12 between its children and a
 * 1px rule under it. It owns the box only; what goes inside (text, a value, a badge) is the caller's. As a link
 * (`as="a"`) the whole row is the target and takes the focus ring.
 */
export function HairlineRow(props: HairlineRowProps) {
  const {
    surface,
    padding,
    inheritText = false,
    direction = "row",
    align = direction === "column" ? "stretch" : "center",
    justify = "between",
    gap = direction === "column" ? 2 : 12,
    wrap = false,
    ruled = true,
    children,
  } = props;
  const common = {
    className: "ss-hairline-row",
    "data-surface": surface,
    "data-padding": padding,
    "data-text": inheritText ? "inherit" : undefined,
    "data-direction": direction === "column" ? "column" : undefined,
    "data-align": align,
    "data-justify": justify,
    "data-gap": gap,
    "data-wrap": wrap ? "true" : undefined,
    "data-ruled": ruled ? "true" : undefined,
  };
  if (props.as === "a") {
    return (
      <a {...common} href={props.href} onClick={props.onClick}>
        {children}
      </a>
    );
  }
  const Tag = props.as ?? "div";
  return <Tag {...common}>{children}</Tag>;
}
