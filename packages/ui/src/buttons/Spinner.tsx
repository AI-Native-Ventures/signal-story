export type SpinnerProps = {
  /** "large" is the 32px ring inside the 112px record button. */
  size?: "default" | "large";
};

/**
 * The one loading ring, shared by buttons, icon buttons, row links and fields.
 * Decorative: the control around it carries `aria-busy` and keeps its label.
 * Size, stroke and colour are CSS custom properties, set on the ring or an ancestor:
 * `--spinner-size`, `--spinner-stroke`, `--spinner-color` (the default colour is the text colour).
 */
export function Spinner({ size = "default" }: SpinnerProps) {
  return <span className="ss-spinner" data-size={size} aria-hidden="true" />;
}
