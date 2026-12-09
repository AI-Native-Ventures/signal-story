import type { SpriteCell } from "./DiscoveryIndustry.vm.ts";

// The Discovery boards draw their pictures as crops of two sprite sheets: the picture is N times as wide as its box and
// is moved by percentages of the box width. Each cell is 320 by 200, so a row is 62.5% of the box width.
const SHEETS = {
  industries: {
    url: new URL(
      "../../../../packages/ui/assets/images/industries-sprite.jpg",
      import.meta.url,
    ).href,
    columns: 6,
  },
  businessTypes: {
    url: new URL(
      "../../../../packages/ui/assets/images/business-types-sprite.jpg",
      import.meta.url,
    ).href,
    columns: 5,
  },
} as const;

const ROW_PERCENT = 62.5;

/** One cell of a sprite sheet, filling the width of its (clipping) box. Decoration: the title beside it says what it is. */
export function SpritePhoto({
  sheet,
  cell,
}: {
  sheet: keyof typeof SHEETS;
  cell: SpriteCell;
}) {
  const { url, columns } = SHEETS[sheet];
  return (
    <img
      src={url}
      alt=""
      draggable={false}
      style={{
        display: "block",
        width: `${columns * 100}%`,
        maxWidth: "none",
        marginLeft: `${-cell.col * 100}%`,
        marginTop: `${-cell.row * ROW_PERCENT}%`,
      }}
    />
  );
}
