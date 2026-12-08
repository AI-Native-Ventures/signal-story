import { ChartTable } from "./ChartTable.tsx";

export type LinePoint = {
  /** The value at this day. */
  value: number;
  /** The day in words for the text alternative and the hover tip ("7 December"). */
  label: string;
  /** The value in words ("R5,500 added so far"). */
  text: string;
};

export type LineChartProps = {
  /** One point per day that has passed, first day first. The last one is today: it gets the guide and the dot. */
  points: LinePoint[];
  /** How many days the x axis covers (31 for December). */
  days: number;
  /** The value at the top gridline. */
  max: number;
  /** Gridlines with their label, bottom first ({ value: 2000, label: "R2,000" }). */
  yTicks: { value: number; label: string }[];
  /** Day labels under the axis ({ day: 5, label: "5" }). */
  xTicks: { day: number; label: string }[];
  /** The words beside today's dot ("R5,500 so far, today"). */
  mark: string;
  /** One sentence that says what the chart shows. */
  summary: string;
  labelHeading?: string;
  valueHeading?: string;
};

// The picture's own coordinates (the viewBox), not CSS lengths: the drawing scales with its box.
const VIEW_WIDTH = 1080;
const VIEW_HEIGHT = 244;
const PLOT_LEFT = 60;
const PLOT_RIGHT = 1060;
const BASELINE = 210;
const TOP = 20;
const Y_LABEL_X = 50;
const LABEL_NUDGE = 4;
const X_LABEL_Y = 232;
const DOT_RADIUS = 6;
const MARK_GAP = 14;
const HIT_WIDTH = 32;

const fixed = (n: number) => n.toFixed(1);

/**
 * A smooth line through the points that never overshoots them: at each point the slope is the harmonic mean of the
 * slopes on either side (zero at a turn or a flat stretch), and each step is one cubic with control points a third
 * of a step along those slopes.
 */
function smoothPath(xs: number[], ys: number[]): string {
  const n = xs.length;
  if (n === 0) return "";
  const first = `M ${fixed(xs[0] ?? 0)} ${fixed(ys[0] ?? 0)}`;
  if (n === 1) return first;
  const secant = (i: number) => ((ys[i + 1] ?? 0) - (ys[i] ?? 0)) / ((xs[i + 1] ?? 0) - (xs[i] ?? 0));
  const slope = (i: number) => {
    if (i === 0) return secant(0);
    if (i === n - 1) return secant(n - 2);
    const a = secant(i - 1);
    const b = secant(i);
    return a * b > 0 ? (2 * a * b) / (a + b) : 0;
  };
  let d = first;
  for (let i = 0; i < n - 1; i++) {
    const x0 = xs[i] ?? 0;
    const x1 = xs[i + 1] ?? 0;
    const third = (x1 - x0) / 3;
    const c1y = (ys[i] ?? 0) + slope(i) * third;
    const c2y = (ys[i + 1] ?? 0) - slope(i + 1) * third;
    d += ` C ${fixed(x0 + third)} ${fixed(c1y)} ${fixed(x1 - third)} ${fixed(c2y)} ${fixed(x1)} ${fixed(ys[i + 1] ?? 0)}`;
  }
  return d;
}

/**
 * A line chart for one month, day by day (admin Main): gridlines with labels at the left, day labels under the
 * axis, a dashed guide at today, and a dot with its label. The picture is hidden from screen readers; a hidden
 * table lists every day. Each day carries its value as a hover tip.
 */
export function LineChart({
  points,
  days,
  max,
  yTicks,
  xTicks,
  mark,
  summary,
  labelHeading,
  valueHeading,
}: LineChartProps) {
  const plotWidth = PLOT_RIGHT - PLOT_LEFT;
  const rise = BASELINE - TOP;
  const xOfDay = (day: number) => PLOT_LEFT + ((day - 1) / (days - 1)) * plotWidth;
  const yOf = (value: number) => BASELINE - (value / max) * rise;
  const xs = points.map((_, i) => xOfDay(i + 1));
  const ys = points.map((p) => yOf(p.value));
  const last = points.length - 1;
  const todayX = xs[last] ?? PLOT_LEFT;
  const todayY = ys[last] ?? BASELINE;

  return (
    <figure className="ss-line-chart">
      <svg
        className="ss-line-chart__svg"
        viewBox={`0 0 ${VIEW_WIDTH} ${VIEW_HEIGHT}`}
        aria-hidden="true"
        focusable="false"
      >
        {yTicks.map((tick) => (
          <g key={tick.label}>
            <line
              className="ss-line-chart__grid"
              x1={PLOT_LEFT}
              x2={PLOT_RIGHT}
              y1={fixed(yOf(tick.value))}
              y2={fixed(yOf(tick.value))}
            />
            <text
              className="ss-line-chart__axis"
              x={Y_LABEL_X}
              y={fixed(yOf(tick.value) + LABEL_NUDGE)}
              textAnchor="end"
            >
              {tick.label}
            </text>
          </g>
        ))}
        {xTicks.map((tick) => (
          <text
            key={tick.day}
            className="ss-line-chart__axis"
            x={fixed(xOfDay(tick.day))}
            y={X_LABEL_Y}
            textAnchor="middle"
          >
            {tick.label}
          </text>
        ))}
        {last >= 0 ? (
          <>
            <line className="ss-line-chart__today" x1={fixed(todayX)} x2={fixed(todayX)} y1={TOP} y2={BASELINE} />
            <path className="ss-line-chart__line" d={smoothPath(xs, ys)} />
            <circle className="ss-line-chart__dot" cx={fixed(todayX)} cy={fixed(todayY)} r={DOT_RADIUS} />
            <text
              className="ss-line-chart__mark"
              x={fixed(todayX + MARK_GAP)}
              y={fixed(todayY + LABEL_NUDGE + 1)}
            >
              {mark}
            </text>
          </>
        ) : null}
        {points.map((point, i) => (
          <rect
            key={point.label}
            className="ss-line-chart__hit"
            x={fixed((xs[i] ?? 0) - HIT_WIDTH / 2)}
            y={TOP}
            width={HIT_WIDTH}
            height={rise}
          >
            <title>{`${point.label}: ${point.text}`}</title>
          </rect>
        ))}
      </svg>
      <ChartTable
        summary={summary}
        rows={points.map((p) => ({ label: p.label, text: p.text }))}
        labelHeading={labelHeading}
        valueHeading={valueHeading}
      />
    </figure>
  );
}
