import { type ReactNode, useId } from "react";

export type CardVariant = "section" | "auth" | "dark";

export type CardProps = {
  /**
   * section: white, 1px hairline, 20 padding, radius 16 (the admin page card).
   * auth: the sign-in and invite card (32 padding, radius 20); the page sets its width.
   * dark: the ink band that sums up a day (row layout, white text).
   */
  variant?: CardVariant;
  /** The card's heading (an `h2`). It also names the card for screen readers. */
  title?: ReactNode;
  /** Sits at the right of the heading row, for example a link to the full list. */
  action?: ReactNode;
  children: ReactNode;
};

/** A box that groups one topic on an admin page. */
export function Card({ variant = "section", title, action, children }: CardProps) {
  const titleId = useId();
  const hasHead = title !== undefined || action !== undefined;
  return (
    <section
      className="ss-card"
      data-variant={variant}
      aria-labelledby={title !== undefined ? titleId : undefined}
    >
      {hasHead ? (
        <div className="ss-card__head">
          {title !== undefined ? (
            <h2 id={titleId} className="ss-card__title">
              {title}
            </h2>
          ) : null}
          {action}
        </div>
      ) : null}
      {children}
    </section>
  );
}
