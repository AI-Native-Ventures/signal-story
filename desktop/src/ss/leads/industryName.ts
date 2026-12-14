import { findVertical } from "@/features/discovery/taxonomy";

/** The business type's name from the id a lead holds; none for an id the taxonomy does not know (the caller shows the id). */
export function industryName(id: string | null): string | undefined {
  return id ? findVertical(id)?.label : undefined;
}
