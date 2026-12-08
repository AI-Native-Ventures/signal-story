import type { ReactNode } from "react";
import { Icon, type IconName } from "../icons/Icon.tsx";
import { tokens } from "../tokens/tokens.ts";

export type EmptyStateProps = {
  /** The glyph in the grey circle. */
  icon: IconName;
  /** What is missing: "No calls right now". */
  title: string;
  /** Why, and what happens next. */
  description?: string;
  /** What to do about it: usually one full-width button. */
  action?: ReactNode;
};

/** A screen or list with nothing in it yet. Fills the space it is given and centres its content. */
export function EmptyState({ icon, title, description, action }: EmptyStateProps) {
  return (
    <div className="ss-empty-state">
      <span className="ss-empty-state__tile" aria-hidden="true">
        <Icon name={icon} size={tokens.icon.size[32]} />
      </span>
      <h2 className="ss-empty-state__title">{title}</h2>
      {description !== undefined ? <p className="ss-empty-state__description">{description}</p> : null}
      {action !== undefined ? <div className="ss-empty-state__action">{action}</div> : null}
    </div>
  );
}
