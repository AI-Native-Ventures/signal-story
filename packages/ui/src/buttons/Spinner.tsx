
export type SpinnerProps = {
  /** "large" is the 32px ring inside the 112px record button. */
  size?: "default" | "large";
};

/** The loading ring. Decorative: the control around it carries `aria-busy` and keeps its label. */
export function Spinner({ size = "default" }: SpinnerProps) {
  return <span className="ss-spinner" data-size={size} aria-hidden="true" />;
}
