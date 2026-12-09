import type { CSSProperties } from "react";

/** The two sprite sheets of the Discovery boards: one picture per industry, one per business type. */
export type SpriteSheet = "industries" | "businessTypes";

/** One picture of a sheet: its column and row (counted from 0, top left). */
export type SpriteCell = { col: number; row: number };

const SHEETS: Record<SpriteSheet, { url: string; columns: number }> = {
  industries: {
    url: new URL("../../assets/images/industries-sprite.jpg", import.meta.url).href,
    columns: 6,
  },
  businessTypes: {
    url: new URL("../../assets/images/business-types-sprite.jpg", import.meta.url).href,
    columns: 5,
  },
};

export type SpritePhotoProps = {
  sheet: SpriteSheet;
  cell: SpriteCell;
};

/**
 * One cell of a sprite sheet, as the boards draw their photos: the sheet is as many times the box wide as it has
 * columns and is moved left and up by whole boxes. Put it in a box that sets the height and clips (a `MediaCard`
 * header, the industry header). It is decoration (`alt=""`): the title next to it says what it shows.
 */
export function SpritePhoto({ sheet, cell }: SpritePhotoProps) {
  const { url, columns } = SHEETS[sheet];
  return (
    <img
      className="ss-sprite-photo"
      src={url}
      alt=""
      draggable={false}
      style={
        {
          "--sprite-columns": columns,
          "--sprite-col": cell.col,
          "--sprite-row": cell.row,
        } as CSSProperties
      }
    />
  );
}
