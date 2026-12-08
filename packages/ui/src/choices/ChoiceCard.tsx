import type { ReactNode } from "react";
import { RadioMark } from "./Radio.tsx";
import { type ForcedState, classes, controlAttributes } from "./shared.ts";

export type ChoiceCardProps = {
  /**
   * `row` (default): a radio mark, then the content, in one line. `compact`: no mark, the content stacks and the
   * screen places a `RadioMark` itself where it wants (pricing cards, logo options).
   */
  variant?: "row" | "compact";
  selected: boolean;
  /** Called with the new value. Not called while disabled. A screen with a pick-one group un-picks the others. */
  onChange: (selected: boolean) => void;
  disabled?: boolean;
  invalid?: boolean;
  describedBy?: string;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
  children: ReactNode;
};

/**
 * A full-width option card, phone only. It is one toggle button: Space or Enter picks it, like a tap. The
 * radio mark inside is a picture of the state, not a second control.
 */
export function ChoiceCard({
  variant = "row",
  selected,
  onChange,
  disabled,
  invalid,
  describedBy,
  forcedState,
  children,
}: ChoiceCardProps) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      className={classes("ss-choice-card", `ss-choice-card--${variant}`)}
      {...controlAttributes({ disabled, invalid, describedBy, forcedState })}
      onClick={() => {
        if (!disabled) onChange(!selected);
      }}
    >
      {variant === "row" ? <RadioMark checked={selected} disabled={disabled} invalid={invalid} /> : null}
      {children}
    </button>
  );
}

export type ChoiceCardTextProps = {
  title: string;
  detail?: string;
};

/** The two-line label of a row card: title, then a smaller detail line. */
export function ChoiceCardText({ title, detail }: ChoiceCardTextProps) {
  return (
    <span className="ss-choice-card__text">
      <span className="ss-choice-card__title">{title}</span>
      {detail ? <span className="ss-choice-card__detail">{detail}</span> : null}
    </span>
  );
}
