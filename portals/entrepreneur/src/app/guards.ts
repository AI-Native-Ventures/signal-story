// Which pages a person may open, from the server's `nextStep` (GET /api/ss/team/me, crates/buzz-core
// ss_entrepreneurs/lifecycle.rs `NextStep`). The server is the authority (403 not_yet); this only keeps a person from
// landing on a page that would answer 403, by sending them to the page their step is about.
//
//   allowedFor("agreement").allows("/agreement")   true
//   allowedFor("agreement").redirect("/calls")     "/agreement"
//   allowedFor("active").allows("/calls")          true
//   redirectFor(null, "/calls")                    "/sign-in"        (signed out)
//
// The lists below are data: a screen task that adds a route adds its prefix to the step that may open it. A prefix covers
// the page itself and everything under it ("/calls" covers "/calls/backs" and "/calls/7", not "/callsx").

/** The server's nextStep values. */
export type NextStep = "sent" | "waiting" | "declined" | "agreement" | "training" | "active";

export const NEXT_STEPS: readonly NextStep[] = ["sent", "waiting", "declined", "agreement", "training", "active"];

/** The pages anyone may open, signed in or not: apply, confirm the number, sign in. */
const PUBLIC_PAGES = ["/join", "/join/about", "/join/code", "/sign-in", "/sign-in/code"];

/** The pages every signed in person has: their account (language, sign out). */
const ALWAYS = ["/me"];

type Step = {
  /** Where this step sends a person who asks for a page that is not theirs yet. */
  home: string;
  /** The pages (and everything under them) this step may open, besides ALWAYS. */
  pages: readonly string[];
};

const STEPS: Record<NextStep, Step> = {
  // Applied: the voice note is in, a person at the office looks at it.
  sent: { home: "/join/sent", pages: ["/join/sent"] },
  // On the waiting list.
  waiting: { home: "/join/waiting", pages: ["/join/waiting"] },
  // Not this time.
  declined: { home: "/join/declined", pages: ["/join/declined"] },
  // Approved, the agreement is not signed yet: only the agreement (and the account).
  agreement: { home: "/agreement", pages: ["/agreement"] },
  // Signed, in training: lessons, quiz, practice call.
  training: { home: "/training", pages: ["/agreement", "/alerts", "/guide", "/training"] },
  // Trial, active, on a break or paused: the working app.
  active: {
    home: "/calls",
    pages: ["/agreement", "/alerts", "/calls", "/chat", "/clients", "/earnings", "/guide", "/link", "/trial"],
  },
};

/** The path without its query, hash or trailing slash ("/calls/?x=1" is "/calls"; "/" stays "/"). */
export function normalizePath(path: string): string {
  const bare = path.split(/[?#]/)[0] ?? "";
  const trimmed = bare.length > 1 ? bare.replace(/\/+$/, "") : bare;
  return trimmed === "" ? "/" : trimmed;
}

/** Is `path` the page `page` or a page under it? Whole segments only. */
const covers = (page: string, path: string) => path === page || path.startsWith(`${page}/`);

/** Is this one of the pages anyone may open? Exact pages: the start of the apply flow and the sign-in pair. */
export function isPublicPage(path: string): boolean {
  const normal = normalizePath(path);
  return PUBLIC_PAGES.includes(normal);
}

export type Allowed = {
  /** The page this step is about. */
  home: string;
  /** May this step open `path`? */
  allows(path: string): boolean;
  /** null when `path` is theirs, else the page to go to instead. */
  redirect(path: string): string | null;
};

/** What a signed in person at `nextStep` may open. An unknown step (a newer server) gets the narrowest: the account only. */
export function allowedFor(nextStep: NextStep): Allowed {
  const step: Step | undefined = Object.hasOwn(STEPS, nextStep) ? STEPS[nextStep] : undefined;
  const home = step?.home ?? "/me";
  const pages = [...ALWAYS, ...(step?.pages ?? [])];
  const allows = (path: string) => {
    const normal = normalizePath(path);
    // A browser has already resolved "." and ".." by the time a path reaches the router; one that did not is not trusted.
    if (normal.split("/").some((segment) => segment === "." || segment === "..")) return false;
    return pages.some((page) => covers(page, normal));
  };
  return { home, allows, redirect: (path) => (allows(path) ? null : home) };
}

/**
 * Where the router sends `path` for a person at `nextStep` (null: signed out), or null to let it open. Signed out: the
 * public pages open, "/" goes to the apply page, everything else to sign in. Signed in: their own pages open, the rest
 * (including the public pages and "/") go to the page their step is about.
 */
export function redirectFor(nextStep: NextStep | null, path: string): string | null {
  const normal = normalizePath(path);
  if (nextStep === null) {
    if (isPublicPage(normal)) return null;
    return normal === "/" ? "/join" : "/sign-in";
  }
  return allowedFor(nextStep).redirect(normal);
}
