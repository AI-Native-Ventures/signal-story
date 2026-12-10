import type { ReactNode } from "react";

export type TableColumn = {
  /** Key into each row's `cells`. */
  key: string;
  /** The header cell. */
  header: ReactNode;
  /** Text alignment of the header and the cells. Numbers are right aligned. Defaults to left. */
  align?: "left" | "right" | "center";
  /** Keeps the header text for screen readers but does not draw it (a column of row actions has no heading). */
  hideHeader?: boolean;
  /** The cells of this column name their row: drawn as `th scope="row"` in the body text style. */
  rowHeader?: boolean;
};

export type TableRow = {
  id: string;
  cells: Readonly<Record<string, ReactNode>>;
  /**
   * Drawn for the eye only: the row is hidden from assistive technology (`aria-hidden` on the row). For a row a board draws
   * that repeats what the headers already say, such as a name under a column's picture. Never for a row that holds data or actions.
   */
  decorative?: boolean;
};

export type TableProps = {
  /** The accessible name of the table. */
  label: string;
  columns: readonly TableColumn[];
  rows: readonly TableRow[];
};

/**
 * A data table with real table semantics: `table`, `th scope="col"` headers, optional `th scope="row"` row
 * headers. Full width, no outer border, a hairline under every cell, no zebra, no row hover (the boards draw none).
 * Cells hold anything, so row actions are the Task 10 buttons placed in a cell: they are in the tab order in
 * reading order, row by row and left to right. A table wider than its box scrolls inside it.
 */
export function Table({ label, columns, rows }: TableProps) {
  return (
    <div className="ss-table-wrap">
      <table className="ss-table" aria-label={label}>
        <thead>
          <tr>
            {columns.map((column) => (
              <th key={column.key} scope="col" data-align={column.align}>
                {column.hideHeader ? <span className="ss-table__sr-only">{column.header}</span> : column.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.id} aria-hidden={row.decorative ? "true" : undefined}>
              {columns.map((column) =>
                column.rowHeader ? (
                  <th key={column.key} scope="row" className="ss-table__row-header" data-align={column.align}>
                    {row.cells[column.key]}
                  </th>
                ) : (
                  <td key={column.key} data-align={column.align}>
                    {row.cells[column.key]}
                  </td>
                ),
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
