import type { ReactNode } from "react";

/** The four heat tones on the boards, as the percent of the accent they carry: 21, 30, 49 and 67. */
export type HeatLevel = 21 | 30 | 49 | 67;

/** A cell that holds a value. A month with no data yet is `null` and is drawn as an empty tile. */
export type HeatCell = { text: string; level: HeatLevel };

export type HeatmapRow = {
  id: string;
  /** Names the row: drawn as `th scope="row"`. */
  label: ReactNode;
  /** A count in the plain right aligned column before the heat cells. */
  count: ReactNode;
  /** One entry per column. */
  cells: ReadonlyArray<HeatCell | null>;
};

export type HeatmapProps = {
  /** The accessible name of the table. */
  label: string;
  /** Headers of the first two columns, then one header per heat column. */
  rowHeader: ReactNode;
  countHeader: ReactNode;
  columns: readonly ReactNode[];
  rows: readonly HeatmapRow[];
};

/**
 * The cohort heat map: a table whose heat columns hold a 36 high rounded tile in one of four tones of the accent.
 * The tile always carries its value as text, so the tone is never the only signal. Built on the Table
 * look (headers, hairlines), with its own cells for the tiles.
 */
export function Heatmap({ label, rowHeader, countHeader, columns, rows }: HeatmapProps) {
  return (
    <div className="ss-table-wrap">
      <table className="ss-table ss-heatmap" aria-label={label}>
        <thead>
          <tr>
            <th scope="col">{rowHeader}</th>
            <th scope="col" data-align="right">
              {countHeader}
            </th>
            {columns.map((column, index) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: the columns are a fixed list of headers
              <th key={index} scope="col" data-align="center">
                {column}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.id}>
              <th scope="row" className="ss-table__row-header">
                {row.label}
              </th>
              <td data-align="right">{row.count}</td>
              {row.cells.map((cell, index) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: the cells follow the column order
                <td key={index} className="ss-heatmap__slot">
                  <div className="ss-heatmap__cell" data-level={cell ? cell.level : "empty"}>
                    {cell ? cell.text : null}
                  </div>
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
