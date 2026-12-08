/** The two designed surfaces. Admin boards are 1440 wide, phone boards 390 x 844. */
export type Surface = "admin" | "phone";

/**
 * Story-only: draws a transient look (hover, focus ring, pressed) without a pointer or the keyboard, so the
 * gallery can compare it with the approved Component states boards. Real screens never pass it.
 */
export type ForcedState = "hover" | "focus" | "pressed";

/** Attributes every choice control puts on its element. */
export function controlAttributes(args: {
  disabled?: boolean;
  invalid?: boolean;
  describedBy?: string;
  forcedState?: ForcedState;
}): Record<string, string | undefined> {
  return {
    "aria-disabled": args.disabled ? "true" : undefined,
    "aria-invalid": args.invalid ? "true" : undefined,
    "aria-describedby": args.describedBy,
    "data-ss-state": args.forcedState,
  };
}

/** class names joined, skipping empty ones. */
export function classes(...names: Array<string | false | undefined | null>): string {
  return names.filter(Boolean).join(" ");
}
