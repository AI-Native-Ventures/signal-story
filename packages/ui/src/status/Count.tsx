export type CountTone = "danger" | "ink";

export type CountProps = {
  /** The number. The caller hides the count at 0. */
  value: number;
  /** Red on the admin nav ("Needs a person"), ink inside a list row. */
  tone?: CountTone;
};

/**
 * A number in a solid pill, 22 high: the count at the right end of a nav row or a list row. Plain text, no role. The
 * row names what is counted (the nav gives its link a name like "Needs a person, 5"), so the number is not read alone.
 */
export function Count({ value, tone = "danger" }: CountProps) {
  return (
    <span className="ss-count" data-tone={tone}>
      {value}
    </span>
  );
}
