export type ProgressTone = "accent" | "muted" | "ink" | "strong" | "success";

export type ProgressBarProps = {
  /** How far along, from 0 to `max`. Values outside the range are held to it. */
  value: number;
  max?: number;
  /** What is being measured, for screen readers ("42 of 500 clients"). Required: a bare bar says nothing. */
  label: string;
  /** Fill colour. accent is the default, muted for the grey "over" look, strong for the dark orange, ink for splits. */
  tone?: ProgressTone;
  /** Track colour: fill (grey), white (on a tinted card) or dark (on the dark panel). */
  track?: "fill" | "white" | "dark";
  /** Fixed track width in px (the 70 and 64 wide ones in tables). Without it the bar fills its parent. */
  width?: number;
};

/** A bar with a track and a fill. The fill is decorative: the numbers are on the `progressbar` role. */
export function ProgressBar({ value, max = 100, label, tone = "accent", track = "fill", width }: ProgressBarProps) {
  const now = Math.min(Math.max(value, 0), max);
  const percent = max > 0 ? (now / max) * 100 : 0;
  return (
    <div
      className="ss-progress-bar"
      data-track={track === "fill" ? undefined : track}
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={max}
      aria-valuenow={now}
      style={width === undefined ? undefined : { width: `${width / 16}rem` }}
    >
      <div className="ss-progress-bar__fill" data-tone={tone} style={{ width: `${percent}%` }} />
    </div>
  );
}
