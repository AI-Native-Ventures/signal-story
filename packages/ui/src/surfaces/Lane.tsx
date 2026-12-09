import type { MouseEvent, ReactNode } from "react";
import { useId } from "react";

/** The colour of the dot before a lane's title: the stage's own colour, all from the palette (accent is the 9 high dot). */
export type LaneDot = "neutral" | "info" | "success" | "person" | "danger" | "accent";

export type LaneProps = {
  title: string;
  /** How many cards the stage holds in all (may be more than are shown). */
  count?: number | string;
  dot?: LaneDot;
  /** The link under the cards when more are hidden, for example "29 more". */
  more?: { label: string; href: string; onClick?: (event: MouseEvent<HTMLElement>) => void };
  children: ReactNode;
};

/** One column of the Outreach and Pipeline boards: a stage with a stack of cards. The page sets its width. */
export function Lane({ title, count, dot = "neutral", more, children }: LaneProps) {
  const titleId = useId();
  return (
    <section className="ss-lane" aria-labelledby={titleId}>
      <div className="ss-lane__head">
        <span className="ss-lane__dot" data-dot={dot} aria-hidden="true" />
        <h2 id={titleId} className="ss-lane__title">
          {title}
        </h2>
        {count !== undefined ? <span className="ss-lane__count">{count}</span> : null}
      </div>
      {children}
      {more ? (
        <a className="ss-lane__more" href={more.href} onClick={more.onClick}>
          {more.label}
        </a>
      ) : null}
    </section>
  );
}

export type QueueCardProps = {
  title: string;
  subtitle?: string;
  /** The last line: a time, a status, or both (a row with a gap). */
  footer?: ReactNode;
  /** Makes the whole card a link. */
  href?: string;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
};

/** A card in a lane: a business, what it does, and where it stands. A link when `href` is set. */
export function QueueCard({ title, subtitle, footer, href, onClick }: QueueCardProps) {
  const body = (
    <>
      <span className="ss-queue-card__title">{title}</span>
      {subtitle !== undefined ? <span className="ss-queue-card__subtitle">{subtitle}</span> : null}
      {footer !== undefined ? <div className="ss-queue-card__footer">{footer}</div> : null}
    </>
  );
  if (href !== undefined) {
    return (
      <a className="ss-queue-card" href={href} onClick={onClick}>
        {body}
      </a>
    );
  }
  return <div className="ss-queue-card">{body}</div>;
}
