import type { AgentName } from "@signal-story/ui";

// The view model of Agents: budgets and schedules (admin/AgentsControl), the pure rules for editing a copy of it, and the typed
// client interface the wiring task fills in. Nothing in this file keeps state or calls a server.

/** The seven agents in the order the board draws them. */
export const AGENT_ORDER: readonly AgentName[] = [
  "scout",
  "messenger",
  "designer",
  "support",
  "success",
  "publisher",
  "bookkeeper",
];

/** What an agent does when it reaches its daily cap. */
export type AtCap = "pause" | "continue";
/** What happens to a job that still fails after its tries. */
export type FailThen = "needs_person" | "skip";

/** One agent's row in the table. Numbers are whole. */
export type AgentRow = {
  slug: AgentName;
  /** The computer the agent works on, in words: "This computer", "Office Mac mini". */
  runsOn: string;
  /** True when `runsOn` is the computer this app is open on (the board draws it in the teal badge). */
  runsHere: boolean;
  /** When it works, in words: "Weekdays, 06:00 to 08:00". Seeded text, there is no editor. */
  works: string;
  /** The most jobs it may do a day (Johannesburg day). */
  dailyCap: number;
  doneToday: number;
  /** The On switch. */
  on: boolean;
};

/** One agent's own test mode switch. */
export type PerAgentTestMode = { id: string; name: string; testMode: boolean };

export type ControlVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  /** Test mode is a live switch with its own confirmation, never part of the draft. */
  testMode: { on: boolean; perAgent: PerAgentTestMode[] };
  totals: {
    jobsToday: number;
    /** The sum of the caps of the agents that are On. */
    allowed: number;
    jobsMonth: number;
    cappedThisMonth: number;
    perClientPerDay: number;
  };
  agents: AgentRow[];
  atCap: AtCap;
  /** Warn me at this percent of a cap. */
  warnPercent: number;
  /** How many times a failed job is tried again. */
  retries: number;
  then: FailThen;
  alertWhatsApp: boolean;
  /** The model says there are edits not saved, so the bar is up before any edit. The first edit or Undo hands over to the draft. */
  dirty: boolean;
};

/** The settings' own start values (budgets.warn_percent 80, failures.retries 2), so a page with no data yet reads as the defaults. */
export function emptyVm(): ControlVm {
  return {
    needsCount: 0,
    testMode: { on: false, perAgent: [] },
    totals: {
      jobsToday: 0,
      allowed: 0,
      jobsMonth: 0,
      cappedThisMonth: 0,
      perClientPerDay: 6,
    },
    agents: [],
    atCap: "pause",
    warnPercent: 80,
    retries: 2,
    // biome-ignore lint/suspicious/noThenProperty: "then" is the field the brief names for the board's "Then" row; it is plain data, never awaited
    then: "needs_person",
    alertWhatsApp: true,
    dirty: false,
  };
}

/** What a person can edit on the page. Numbers are text while they are typed. */
export type ControlDraft = {
  agents: { slug: AgentName; cap: string; on: boolean }[];
  atCap: AtCap;
  warnPercent: string;
  retries: string;
  then: FailThen;
  alertWhatsApp: boolean;
};

/** The draft a view model starts from. Reads only saved settings, never the live counters. */
export function toDraft(vm: ControlVm): ControlDraft {
  return {
    agents: vm.agents.map((a) => ({
      slug: a.slug,
      cap: String(a.dailyCap),
      on: a.on,
    })),
    atCap: vm.atCap,
    warnPercent: String(vm.warnPercent),
    retries: String(vm.retries),
    // biome-ignore lint/suspicious/noThenProperty: plain data field named by the brief, never awaited
    then: vm.then,
    alertWhatsApp: vm.alertWhatsApp,
  };
}

/** One edit, as the screen reports it. */
export type ControlChange =
  | { kind: "cap"; slug: AgentName; value: string }
  | { kind: "agentOn"; slug: AgentName; on: boolean }
  | { kind: "atCap"; value: AtCap }
  | { kind: "warnPercent"; value: string }
  | { kind: "retries"; value: string }
  | { kind: "then"; value: FailThen }
  | { kind: "alertWhatsApp"; on: boolean };

/** A copy of `draft` with one edit applied. Never changes `draft`. An edit that names an agent not on the page changes nothing. */
export function applyChange(
  draft: ControlDraft,
  change: ControlChange,
): ControlDraft {
  switch (change.kind) {
    case "cap":
      return {
        ...draft,
        agents: draft.agents.map((a) =>
          a.slug === change.slug ? { ...a, cap: change.value } : a,
        ),
      };
    case "agentOn":
      return {
        ...draft,
        agents: draft.agents.map((a) =>
          a.slug === change.slug ? { ...a, on: change.on } : a,
        ),
      };
    case "atCap":
      return { ...draft, atCap: change.value };
    case "warnPercent":
      return { ...draft, warnPercent: change.value };
    case "retries":
      return { ...draft, retries: change.value };
    case "then":
      // biome-ignore lint/suspicious/noThenProperty: plain data field named by the brief, never awaited
      return { ...draft, then: change.value };
    case "alertWhatsApp":
      return { ...draft, alertWhatsApp: change.on };
  }
}

/** The field key of an agent's cap, for errors. */
export const capKey = (slug: AgentName): string => `cap:${slug}`;

/** Every number is whole. A cap is 1 or more (a cap of 0 is refused here), a percent is 1 to 100, tries are 0 to 5. */
export const WARN_RANGE = { min: 1, max: 100 } as const;
export const RETRY_RANGE = { min: 0, max: 5 } as const;
/** The server accepts caps up to 10,000 (PUT /api/ss/budgets/{agent}). */
export const CAP_MAX = 10000;

const WHOLE = /^\d+$/;

/** The whole number a field holds, or undefined when it is not one. Spaces around it are ignored. */
export function wholeNumber(text: string): number | undefined {
  const trimmed = text.trim();
  if (!WHOLE.test(trimmed)) return undefined;
  const n = Number(trimmed);
  return Number.isSafeInteger(n) ? n : undefined;
}

/** What is wrong with a draft, by field. The one message is the Component states "Use numbers only". */
export function validate(draft: ControlDraft): Record<string, "numbersOnly"> {
  const errors: Record<string, "numbersOnly"> = {};
  for (const { slug, cap } of draft.agents) {
    const n = wholeNumber(cap);
    if (n === undefined || n < 1 || n > CAP_MAX)
      errors[capKey(slug)] = "numbersOnly";
  }
  const warn = wholeNumber(draft.warnPercent);
  if (warn === undefined || warn < WARN_RANGE.min || warn > WARN_RANGE.max) {
    errors.warnPercent = "numbersOnly";
  }
  const tries = wholeNumber(draft.retries);
  if (
    tries === undefined ||
    tries < RETRY_RANGE.min ||
    tries > RETRY_RANGE.max
  ) {
    errors.retries = "numbersOnly";
  }
  return errors;
}

/**
 * What one Save changes, by the names the server uses. Only what differs from `base`; empty when nothing does. Assumes both
 * drafts are valid (Save is blocked otherwise), so numbers are read with `wholeNumber`.
 */
export type ControlPatch = {
  /** PUT /api/ss/budgets/{agent} { dailyJobCap, on }, one entry per agent whose cap or switch changed. */
  agents?: { slug: AgentName; dailyJobCap: number; on: boolean }[];
  /** The settings: budgets.pause_at_cap, budgets.warn_percent, failures.retries, failures.then_needs_person, failures.alert_whatsapp. */
  settings?: {
    "budgets.pause_at_cap"?: boolean;
    "budgets.warn_percent"?: number;
    "failures.retries"?: number;
    "failures.then_needs_person"?: boolean;
    "failures.alert_whatsapp"?: boolean;
  };
};

export function patchOf(base: ControlDraft, draft: ControlDraft): ControlPatch {
  const patch: ControlPatch = {};
  const agents: NonNullable<ControlPatch["agents"]> = [];
  for (const next of draft.agents) {
    const was = base.agents.find((a) => a.slug === next.slug);
    const cap = wholeNumber(next.cap);
    if (cap === undefined) continue;
    if (!was || wholeNumber(was.cap) !== cap || was.on !== next.on) {
      agents.push({ slug: next.slug, dailyJobCap: cap, on: next.on });
    }
  }
  if (agents.length > 0) patch.agents = agents;
  const settings: NonNullable<ControlPatch["settings"]> = {};
  if (draft.atCap !== base.atCap) {
    settings["budgets.pause_at_cap"] = draft.atCap === "pause";
  }
  const warn = wholeNumber(draft.warnPercent);
  if (warn !== undefined && warn !== wholeNumber(base.warnPercent)) {
    settings["budgets.warn_percent"] = warn;
  }
  const tries = wholeNumber(draft.retries);
  if (tries !== undefined && tries !== wholeNumber(base.retries)) {
    settings["failures.retries"] = tries;
  }
  if (draft.then !== base.then) {
    settings["failures.then_needs_person"] = draft.then === "needs_person";
  }
  if (draft.alertWhatsApp !== base.alertWhatsApp) {
    settings["failures.alert_whatsapp"] = draft.alertWhatsApp;
  }
  if (Object.keys(settings).length > 0) patch.settings = settings;
  return patch;
}

/**
 * The calls the wiring task makes (P6-T37). The shapes are assumed from P6-T22's brief and report: GET /api/ss/budgets returns
 * seven rows and `totals {jobsToday, allowed, cappedThisMonth, perClientPerDay}` (jobsMonth is NOT in that answer yet), and
 * PUT /api/ss/budgets/{agent} takes { dailyJobCap, on }. The five settings are written through the settings registry.
 * A Save must be one atomic write (a rejection leaves nothing half saved), so `save` takes the whole patch.
 */
export type ControlClient = {
  load(): Promise<ControlVm>;
  save(patch: ControlPatch): Promise<void>;
  setTestMode(on: boolean): Promise<void>;
  setAgentTestMode(id: string, on: boolean): Promise<void>;
};
