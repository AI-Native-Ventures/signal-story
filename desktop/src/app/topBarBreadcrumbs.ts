/**
 * Default breadcrumb trail for the shell top bar, by route. A screen that
 * needs a richer trail (a project, a person) portals its own content into the
 * bar through `AppTopChromePortal`, which replaces this default.
 *
 * The last segment is the current page; earlier segments are the area it
 * belongs to. Labels follow the sidebar so the bar and the navigation agree.
 */
type Crumb = { label: string };

export type MapShellTrail = { part: string; job: string } | { screen: string };

/** Optional screen data used when a route ID is not enough to identify its part. */
export type MapShellTrailContext = {
  channelName?: string | null;
};

const MAP_SHELL_JOB_ROUTES: Array<{
  match: (pathname: string) => boolean;
  part: string;
  job: string;
}> = [
  {
    match: (path) => path === "/discovery" || path.startsWith("/discovery/"),
    part: "Sales",
    job: "Lead finding",
  },
  {
    match: (path) => path === "/leads" || path.startsWith("/sales/lead"),
    part: "Sales",
    job: "Outreach",
  },
  { match: (path) => path === "/pipeline", part: "Sales", job: "Outreach" },
  {
    match: (path) => path.startsWith("/whatsapp/batches/"),
    part: "Sales",
    job: "Outreach",
  },
];

const MAP_SHELL_SCREEN_NAMES: Record<string, string> = {
  "/asks/new": "New ask",
  "/hire/configure": "Configure employee",
  "/hire/review": "Review hire",
  "/hire/success": "Hired",
  "/messages/new": "New message",
  "/navigation/history": "History",
  "/navigation/start": "Start",
  "/settings": "Settings",
  "/team": "Team",
  "/today/needs-you": "Needs you",
};

/** Return the one or two labels shown after Map in the redesign shell. */
function legacyMapShellTrailForPath(pathname: string): MapShellTrail | null {
  const path = pathname.split(/[?#]/, 1)[0].replace(/\/$/, "") || "/";
  if (path === "/" || path === "/company/map") return null;

  const job = MAP_SHELL_JOB_ROUTES.find((entry) => entry.match(path));
  if (job) return { part: job.part, job: job.job };

  const exactName = MAP_SHELL_SCREEN_NAMES[path];
  if (exactName) return { screen: exactName };
  if (path.startsWith("/team/")) return { screen: "Team member" };
  if (path.startsWith("/clients/")) return { screen: "Client" };
  if (path.startsWith("/asks/")) return { screen: "Ask" };
  if (path.startsWith("/channels/pins/")) return { screen: "Pins" };
  if (path.startsWith("/channels/")) return { screen: "Chat" };

  const lastSegment = path.split("/").filter(Boolean).at(-1) ?? "Workspace";
  return {
    screen: lastSegment
      .replace(/[-_]+/g, " ")
      .replace(/\b\w/g, (letter) => letter.toUpperCase()),
  };
}

const MAP_SHELL_ROUTE_JOBS: Array<{
  match: (pathname: string) => boolean;
  part: string;
  job: string;
}> = [
  {
    match: (path) => path === "/discovery" || path === "/campaign",
    part: "Sales",
    job: "Lead finding",
  },
  {
    match: (path) =>
      path === "/leads" ||
      path === "/lists" ||
      path.startsWith("/lists/") ||
      path.startsWith("/sales/lead"),
    part: "Sales",
    job: "Outreach",
  },
  { match: (path) => path === "/pipeline", part: "Sales", job: "Outreach" },
  {
    match: (path) => path.startsWith("/whatsapp/batches/"),
    part: "Sales",
    job: "Outreach",
  },
];

/** Return the board-derived part/job trail, or the screen name when unmapped. */
export function mapShellTrailForPath(
  pathname: string,
  context: MapShellTrailContext = {},
): MapShellTrail | null {
  const path = pathname.split(/[?#]/, 1)[0].replace(/\/$/, "") || "/";
  if (path === "/" || path === "/company/map") return null;

  const channelName = context.channelName?.trim().toLocaleLowerCase();
  if (path.startsWith("/channels/") && channelName === "outreach") {
    return { part: "Sales", job: "Outreach" };
  }
  if (path.startsWith("/channels/pins/")) {
    return { screen: "Pins" };
  }
  if (path.startsWith("/channels/") && context.channelName?.trim()) {
    return { screen: context.channelName.trim() };
  }

  // Customers belong to no company part, so they get a screen label.
  if (path.startsWith("/clients/record/")) return { screen: "Customer record" };
  if (path === "/clients") return { screen: "Customers" };
  if (/^\/clients\/[^/]+$/.test(path)) return { screen: "Customer" };

  const mappedJob = MAP_SHELL_ROUTE_JOBS.find((entry) => entry.match(path));
  if (mappedJob) return { part: mappedJob.part, job: mappedJob.job };

  return legacyMapShellTrailForPath(path);
}

const SALES_PAGES: Record<string, string> = {
  lead: "Lead",
};

const HIRE_PAGES: Record<string, string> = {
  configure: "Configure employee",
  review: "Review hire",
  success: "Hired",
};

function trail(...labels: string[]): Crumb[] {
  return labels.map((label) => ({ label }));
}

export function breadcrumbForPath(pathname: string): Crumb[] | null {
  const segments = pathname.split("/").filter(Boolean);
  const [first, second] = segments;

  switch (first) {
    case "company":
      if (second === "map") return trail("Company", "Company map");
      return trail("Company");
    case "team":
      return segments.length > 1
        ? trail("Company", "Team", "Member")
        : trail("Company", "Team");
    case "hire":
      return trail("Company", "Team", HIRE_PAGES[second ?? ""] ?? "Hire");
    case "discovery":
      if (second === "campaigns") {
        return trail("Business", "Discovery", "All campaigns");
      }
      return trail("Business", "Discovery");
    case "campaign":
      return trail("Business", "Discovery", "Campaign");
    case "leads":
      return trail("Business", "Sales", "Leads");
    case "pipeline":
      return trail("Business", "Sales", "Pipeline");
    case "sales":
      return second === "lead"
        ? trail("Business", "Sales", "Leads", "Lead")
        : trail("Business", "Sales", SALES_PAGES[second ?? ""] ?? "Overview");
    case "clients":
      return segments.length > 1
        ? trail("Business", "Clients", "Client")
        : trail("Business", "Clients");
    default:
      return null;
  }
}
