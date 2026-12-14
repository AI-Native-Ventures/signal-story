import type { AdminNavId } from "@signal-story/ui";
import { HELD_SECTIONS } from "./holding.ts";
import { SECTION_PATHS, isAtOrBelow, sectionOf } from "./sections.ts";

/** What the app puts on screen for an address. */
export type RouteChoice =
  /** The route's own screen. */
  | { kind: "page" }
  /** The holding page for a section that is not built yet (canary builds). */
  | { kind: "holding"; section: AdminNavId }
  /** Not available on this build: go to this address instead (Home). */
  | { kind: "redirect"; to: string };

/** A section is held when it is listed in holding.ts and the address is not one it stands in for under another path. */
export function heldSectionAt(pathname: string): AdminNavId | null {
  const section = sectionOf(pathname);
  if (section === null) return null;
  const held = HELD_SECTIONS[section];
  if (held === undefined) return null;
  if (held.link !== undefined && isAtOrBelow(pathname, held.link)) return null;
  return section;
}

/**
 * The rule for an address: a built section opens its page; a held one opens the holding page on a canary build and sends
 * the person Home on any other, so nothing half built is reachable from a release build.
 */
export function chooseRoute(pathname: string, canary: boolean): RouteChoice {
  const section = heldSectionAt(pathname);
  if (section === null) return { kind: "page" };
  if (canary) return { kind: "holding", section };
  return { kind: "redirect", to: SECTION_PATHS.home };
}

/** The nav items that look switched off on this build: every held section, unless this is a canary build. */
export function disabledSections(canary: boolean): AdminNavId[] {
  if (canary) return [];
  return (Object.keys(HELD_SECTIONS) as AdminNavId[]).filter(
    (section) => HELD_SECTIONS[section] !== undefined,
  );
}

/** Where a nav item goes: its own address, or the one it stands in for while it is held. */
export function pathFor(section: AdminNavId): string {
  return HELD_SECTIONS[section]?.link ?? SECTION_PATHS[section];
}
