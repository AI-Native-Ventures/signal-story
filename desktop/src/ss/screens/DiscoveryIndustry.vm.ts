/** One picture in a sprite sheet: column and row of the cell (each cell is one card header). */
export type SpriteCell = { col: number; row: number };

/** A business type card on the industry page. */
export type BusinessTypeCard = {
  id: string;
  /** The sector it belongs to; one of `IndustryVm.sectors`. */
  sector: string;
  name: string;
  /** What people call it, comma separated. May be empty. */
  examples: string;
  /** Its picture, or null for a card with no photo yet. */
  photo: SpriteCell | null;
  selected: boolean;
};

/** The industry page ("Discovery: one industry"): its header, sector chips and business type cards. */
export type IndustryVm = {
  name: string;
  /** Shows the "Fits us now" badge. */
  fitsNow: boolean;
  blurb: string;
  photo: SpriteCell;
  /** The sector chips after "All types", in the order drawn. */
  sectors: string[];
  types: BusinessTypeCard[];
  /** Types picked on other industry pages: they count in the bottom line but are not cards here. */
  alsoSelected: { id: string; name: string }[];
};
