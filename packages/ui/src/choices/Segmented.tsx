import { type KeyboardEvent, type ReactNode, useRef } from "react";
import { type ForcedState, type Surface, classes } from "./shared.ts";

export type SegmentedOptionSpec = {
  value: string;
  label: ReactNode;
  /** Disables this option only. */
  disabled?: boolean;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
};

export type SegmentedProps = {
  surface: Surface;
  options: readonly SegmentedOptionSpec[];
  value: string;
  /** Called with the picked option's value. Not called while the control (or that option) is disabled. */
  onChange: (value: string) => void;
  /** What the control chooses, read by screen readers ("Show", "Range"). */
  label: string;
  /** Disables every option. The picked one stays picked, drawn muted. */
  disabled?: boolean;
  /** Admin only: the options share the track's width equally instead of sizing to their text. */
  stretch?: boolean;
  /** Admin only: 16 px of side padding on each option instead of 12 (the search row on the Leads screen). */
  wide?: boolean;
};

/**
 * Pick one of two to four options in a pale track. Drawn behaviour: it is a radio group, so Tab enters it once,
 * on the picked option, and the arrow keys (Home and End too) move to the next enabled option and pick it, as
 * native radios do. Click and Space pick the option under the pointer or focus.
 */
export function Segmented({ surface, options, value, onChange, label, disabled, stretch, wide }: SegmentedProps) {
  const buttons = useRef<Array<HTMLButtonElement | null>>([]);
  const isOff = (i: number) => Boolean(disabled || options[i]?.disabled);
  const enabled = options.map((_, i) => i).filter((i) => !isOff(i));
  const pickedIndex = options.findIndex((o) => o.value === value);
  // One tab stop: the picked option, or the first enabled one when nothing (enabled) is picked.
  const tabStop = enabled.includes(pickedIndex) ? pickedIndex : (enabled[0] ?? pickedIndex);

  const pick = (index: number) => {
    const option = options[index];
    if (!option || isOff(index)) return;
    onChange(option.value);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (disabled || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const at = Math.max(0, enabled.indexOf(buttons.current.findIndex((b) => b === document.activeElement)));
    let next: number | undefined;
    if (event.key === "ArrowRight" || event.key === "ArrowDown") next = enabled[(at + 1) % enabled.length];
    else if (event.key === "ArrowLeft" || event.key === "ArrowUp") next = enabled[(at - 1 + enabled.length) % enabled.length];
    else if (event.key === "Home") next = enabled[0];
    else if (event.key === "End") next = enabled[enabled.length - 1];
    if (next === undefined) return;
    event.preventDefault();
    buttons.current[next]?.focus();
    pick(next);
  };

  return (
    // biome-ignore lint/a11y/useSemanticElements: a radiogroup of buttons, so the options can be styled as drawn
    <div
      role="radiogroup"
      aria-label={label}
      aria-disabled={disabled ? "true" : undefined}
      className={classes("ss-segmented", `ss-segmented--${surface}`, stretch && "ss-segmented--stretch", wide && "ss-segmented--wide")}
      onKeyDown={onKeyDown}
    >
      {options.map((option, i) => (
        <button
          key={option.value}
          ref={(el) => {
            buttons.current[i] = el;
          }}
          type="button"
          role="radio"
          aria-checked={i === pickedIndex}
          aria-disabled={isOff(i) ? "true" : undefined}
          tabIndex={i === tabStop ? 0 : -1}
          className="ss-segmented__option"
          data-ss-state={option.forcedState}
          onClick={() => pick(i)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}
