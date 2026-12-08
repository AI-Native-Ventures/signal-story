import { tokens } from "../tokens/tokens.ts";
import { ChartTable } from "./ChartTable.tsx";

export type DayBar = {
  /** Which day or period this bar is, for the text alternative ("Mon 15 Dec"). */
  label: string;
  value: number;
  /** The value in words ("3 previews"). It is the hover tip of the bar and the cell of the text alternative. */
  text: string;
};

export type DayBarsProps = {
  bars: DayBar[];
  /** The value that gets the tallest bar. */
  max: number;
  /** Index of the bar drawn in the accent colour (today). */
  current?: number;
  /** One sentence that says what the chart shows. */
  summary: string;
  labelHeading?: string;
  valueHeading?: string;
};

/**
 * A row of plain bars, one per day, for a small card (admin Agent: "Previews a day"). Bar heights are a floor plus
 * a share of the range, so a day with nothing still shows a stub. The bars are a picture only: the same numbers
 * are in a hidden table.
 */
export function DayBars({ bars, max, current, summary, labelHeading, valueHeading }: DayBarsProps) {
  const { chartBarFloor, chartBarRange } = tokens.layout.admin;
  return (
    <figure className="ss-day-bars">
      {bars.map((bar, index) => {
        // 1/64 px steps: the same grid the browser lays out on, so a share like 3/7 lands on a whole pixel.
        const height = Math.round((chartBarFloor + (bar.value / max) * chartBarRange) * 64) / 64;
        return (
          <div
            key={bar.label}
            className="ss-day-bars__bar"
            data-current={index === current ? "true" : undefined}
            title={bar.text}
            style={{ height: `${height / 16}rem` }}
            aria-hidden="true"
          />
        );
      })}
      <ChartTable summary={summary} rows={bars} labelHeading={labelHeading} valueHeading={valueHeading} />
    </figure>
  );
}
