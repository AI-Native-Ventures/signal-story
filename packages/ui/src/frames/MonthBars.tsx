import { ChartTable } from "./ChartTable.tsx";

export type MonthBar = {
  /** The short name under the bar ("Jul"). */
  label: string;
  value: number;
  /** The short value over the bar ("R2k"). Left out for an empty month. */
  valueLabel?: string;
  /** The value in words ("R2,000"). It is the cell of the text alternative, and the hover tip after the period. */
  text: string;
  /** The full period ("Jul 2026") for the text alternative and the hover tip. Falls back to `label`. */
  period?: string;
};

export type MonthBarsProps = {
  bars: MonthBar[];
  /** The value that gets the tallest bar. */
  max: number;
  /** Index of the bar drawn in the accent colour (this month). */
  current?: number;
  /** One sentence that says what the chart shows. */
  summary: string;
  labelHeading?: string;
  valueHeading?: string;
};

// The picture's own coordinates (the viewBox), not CSS lengths: the drawing scales with its box.
const VIEW_WIDTH = 520;
const VIEW_HEIGHT = 220;
const BASELINE = 190;
const LINE_FROM = 24;
const LINE_TO = 504;
const FIRST_BAR = 30;
const BAR_WIDTH = 30;
const BAR_STEP = 41;
/** Height of the bar that has the largest value. */
const RISE = 137.5;
/** An empty month still shows a stub this high. */
const STUB = 2;
const VALUE_GAP = 8;
const MONTH_LABEL_Y = 210;
const CORNER = 3;

/**
 * Month bars with a baseline, a value over each bar and the month under it (admin Payments). Drawn as one scaling
 * picture that is as wide as its box. The picture is hidden from screen readers; a hidden table holds the same
 * numbers. Each bar carries its value as a hover tip.
 */
export function MonthBars({ bars, max, current, summary, labelHeading, valueHeading }: MonthBarsProps) {
  return (
    <figure className="ss-month-bars">
      <svg
        className="ss-month-bars__svg"
        viewBox={`0 0 ${VIEW_WIDTH} ${VIEW_HEIGHT}`}
        aria-hidden="true"
        focusable="false"
      >
        <line className="ss-month-bars__base" x1={LINE_FROM} x2={LINE_TO} y1={BASELINE} y2={BASELINE} />
        {bars.map((bar, index) => {
          const x = FIRST_BAR + index * BAR_STEP;
          const centre = x + BAR_WIDTH / 2;
          const height = bar.value > 0 ? Math.max(STUB, (bar.value / max) * RISE) : STUB;
          const top = BASELINE - height;
          return (
            <g key={bar.label}>
              <rect
                className="ss-month-bars__bar"
                data-state={bar.value <= 0 ? "empty" : index === current ? "current" : undefined}
                x={x}
                y={top}
                width={BAR_WIDTH}
                height={height}
                rx={CORNER}
              >
                <title>{`${bar.period ?? bar.label}: ${bar.text}`}</title>
              </rect>
              {bar.valueLabel !== undefined && bar.value > 0 ? (
                <text className="ss-month-bars__value" x={centre} y={top - VALUE_GAP} textAnchor="middle">
                  {bar.valueLabel}
                </text>
              ) : null}
              <text className="ss-month-bars__month" x={centre} y={MONTH_LABEL_Y} textAnchor="middle">
                {bar.label}
              </text>
            </g>
          );
        })}
      </svg>
      <ChartTable
        summary={summary}
        rows={bars.map((bar) => ({ label: bar.period ?? bar.label, text: bar.text }))}
        labelHeading={labelHeading}
        valueHeading={valueHeading}
      />
    </figure>
  );
}
