import type { AdminNavId } from "@signal-story/ui";

// The 15 places in the admin nav and the address each one lives at. The nav itself (labels, icons, groups, order) is drawn
// by the library's AdminNav; this file only says where a destination is and which destination an address belongs to.

/** The 15 destinations, in nav order. */
export const SECTIONS: readonly AdminNavId[] = [
  "home",
  "channels",
  "pipeline",
  "needs",
  "leads",
  "outreach",
  "previews",
  "clients",
  "requests",
  "setup",
  "posts",
  "revenue",
  "entrepreneurs",
  "agents",
  "settings",
];

/** The address of each destination. Home is the root. */
export const SECTION_PATHS: Readonly<Record<AdminNavId, string>> = {
  home: "/",
  channels: "/channels",
  pipeline: "/pipeline",
  needs: "/needs",
  leads: "/discovery",
  outreach: "/outreach",
  previews: "/previews",
  clients: "/clients",
  requests: "/requests",
  setup: "/setup",
  posts: "/posts",
  revenue: "/revenue",
  entrepreneurs: "/entrepreneurs",
  agents: "/agents",
  settings: "/settings",
};

/** A path is at `base` when it is `base` or below it ("/pipeline" and "/pipeline/x", never "/pipelines"). */
export function isAtOrBelow(pathname: string, base: string): boolean {
  return pathname === base || pathname.startsWith(`${base}/`);
}

/**
 * The destination an address belongs to, or `null` for an address outside the 15 (Colony's own pages, which have no place
 * in the nav, and the standalone pages). The root is Home and nothing below it is: "/x" is not Home.
 */
export function sectionOf(pathname: string): AdminNavId | null {
  if (pathname === "/" || pathname === "") return "home";
  for (const section of SECTIONS) {
    if (section === "home") continue;
    if (isAtOrBelow(pathname, SECTION_PATHS[section])) return section;
  }
  return null;
}
