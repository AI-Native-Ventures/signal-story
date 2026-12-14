import type { AdminNavId } from "@signal-story/ui";

// The sections whose screens are not wired yet. A section listed here opens a plain holding page, and only on a canary build
// (VITE_SS_CHANNEL=canary): any other build shows its nav item switched off and sends its address to Home, so nothing
// half built is ever in front of a client's admin.
//
// The rule for every later phase: when a phase wires a section (its route file renders the real screen), it DELETES that
// section's line here and changes nothing else in this file. A line is `<section>: {},`; one that stands in for a screen
// built under another address says so with `link` (the section's nav item then goes there, and that address and everything
// below it is not held).
//
// Home and Settings are built in Phase 1 and are never held. The Settings items that are not built yet are held by the
// Settings layout itself, not here.

export type HeldSection = {
  /** The address the nav item goes to instead of the holding page, until the section is built. */
  link?: string;
};

export const HELD_SECTIONS: Readonly<Partial<Record<AdminNavId, HeldSection>>> =
  {
    channels: {},
    needs: {},
    leads: { link: "/discovery/leads" },
    outreach: {},
    previews: {},
    clients: {},
    requests: {},
    setup: {},
    posts: {},
    revenue: {},
    entrepreneurs: {},
    agents: {},
  };
