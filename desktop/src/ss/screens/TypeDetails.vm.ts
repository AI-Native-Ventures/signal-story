import type { SpriteCell } from "./DiscoveryIndustry.vm.ts";

/** The business type details card ("Discovery: business type details"). */
export type TypeDetailsVm = {
  name: string;
  description: string;
  photo: SpriteCell;
  /** "You might call it": other names for the type. */
  aliases: string[];
  /** Every tag of the type (60 on the board), most useful first. */
  tags: string[];
  /** The tags already picked, at most 3. */
  selectedTags: string[];
  /** How many tags show before "Show all". */
  visibleTagCount: number;
  /** "Find this type in": the industries it sits under. */
  findIn: string[];
  /** "Also try": the names of related business types. */
  alsoTry: string[];
};
