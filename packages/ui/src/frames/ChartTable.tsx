import { t } from "@signal-story/i18n";

export type ChartRow = {
  /** The period or name of this bar or point, for example "Jul 2026". */
  label: string;
  /** The value in words, for example "R2,000" or "3 previews". */
  text: string;
};

export type ChartTableProps = {
  /** One sentence that says what the chart shows. It names the table for screen readers. */
  summary: string;
  rows: ChartRow[];
  labelHeading?: string;
  valueHeading?: string;
};

/**
 * The text alternative of a chart: every value as a table row, out of the layout and out of sight, so a person
 * who cannot see the picture reads the same numbers. The picture itself is hidden from screen readers.
 * The table sits in a one pixel clipped box; the caller must be `position: relative` (the charts are).
 */
export function ChartTable({ summary, rows, labelHeading, valueHeading }: ChartTableProps) {
  return (
    <div className="ss-chart-table">
      <table>
        <caption>{summary}</caption>
        <thead>
          <tr>
            <th scope="col">{labelHeading ?? t("frames.chart.period")}</th>
            <th scope="col">{valueHeading ?? t("frames.chart.value")}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.label}>
              <th scope="row">{row.label}</th>
              <td>{row.text}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
