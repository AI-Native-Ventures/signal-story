/**
 * Browser pacing on the Mac (P6-T30). One job per site, a gap between posts,
 * work hours, an hourly limit. It mirrors the server's numbers
 * (crates/ss-p6-rules `pace` and `gap_for`) and defers to the server: a 429
 * makes the site wait, a 409 means another job holds it. The server decides;
 * this is the first filter and it fails slow.
 *
 * Memory and timers: no timers at all (every wait is a time compared lazily),
 * at most `maxSites` entries, and per site at most `hourlyLimit` post times.
 * The memory does not grow with the number of actions.
 */

const MINUTE_MS = 60_000;
const HOUR_MS = 3_600_000;
const JOHANNESBURG_OFFSET_MS = 2 * HOUR_MS;
const MAX_GAP_MINUTES = 120;
const MAX_HOURLY_LIMIT = 100;
const MAX_BACKOFF_MS = 120 * MINUTE_MS;
const DEFAULT_BACKOFF_MS = MINUTE_MS;
const SITE_PATTERN = /^[a-z0-9][a-z0-9._-]{0,99}$/u;
const UUID_PATTERN =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/iu;
const MASK_64 = (1n << 64n) - 1n;

// Defaults (invented where the server has none to copy): hours and gap follow
// the brief's examples and the Rust tests; the hourly limit follows the Rust test.
const DEFAULTS = Object.freeze({
  startMinute: 480,
  endMinute: 1080,
  gapMin: 2,
  gapMax: 5,
  hourlyLimit: 20,
  maxSites: 64,
  busyTtlMinutes: 30,
});

function toInstant(value) {
  if (value instanceof Date) return value.getTime();
  if (typeof value === "number") return value;
  if (typeof value === "string") return Date.parse(value);
  return Number.NaN;
}

/**
 * Whether an instant is inside the work window, read in Johannesburg time
 * (UTC+2, no daylight saving). Start is inclusive, end exclusive, and a window
 * that wraps midnight is allowed. An empty window, a minute past 1440 or
 * anything that is not a whole number refuses all work.
 */
export function insideHours(instant, startMinute, endMinute) {
  const ms = toInstant(instant);
  if (!Number.isFinite(ms)) return false;
  for (const m of [startMinute, endMinute])
    if (!Number.isInteger(m) || m < 0 || m > 1440) return false;
  if (startMinute === endMinute) return false;
  const local = Math.floor(ms / 1000) + JOHANNESBURG_OFFSET_MS / 1000;
  const minute = Math.floor((((local % 86_400) + 86_400) % 86_400) / 60);
  return startMinute < endMinute
    ? minute >= startMinute && minute < endMinute
    : minute >= startMinute || minute < endMinute;
}

function mix(input) {
  let x = input & MASK_64;
  x ^= x >> 30n;
  x = (x * 0xbf58476d1ce4e5b9n) & MASK_64;
  x ^= x >> 27n;
  x = (x * 0x94d049bb133111ebn) & MASK_64;
  return (x ^ (x >> 31n)) & MASK_64;
}

function clampMinutes(value, fallback) {
  if (!Number.isFinite(value)) return fallback;
  return Math.min(MAX_GAP_MINUTES, Math.max(0, Math.floor(value)));
}

/**
 * The gap after a run's post, in milliseconds: a whole number of seconds
 * between min and max minutes (both inclusive), the same for the same run id
 * as the server's `gap_for`. Bounds the wrong way round are swapped. A run id
 * that is not a UUID takes the longest gap.
 */
export function gapFor(
  runId,
  minMinutes = DEFAULTS.gapMin,
  maxMinutes = DEFAULTS.gapMax,
) {
  const a = clampMinutes(minMinutes, DEFAULTS.gapMin);
  const b = clampMinutes(maxMinutes, DEFAULTS.gapMax);
  const lo = Math.min(a, b);
  const hi = Math.max(a, b);
  if (typeof runId !== "string" || !UUID_PATTERN.test(runId))
    return hi * MINUTE_MS;
  const bits = BigInt(`0x${runId.replaceAll("-", "")}`);
  const h = mix(mix(bits & MASK_64) ^ (bits >> 64n));
  const span = BigInt((hi - lo) * 60 + 1);
  return (lo * 60 + Number(h % span)) * 1000;
}

function normalizeSite(site) {
  if (typeof site !== "string") return null;
  const name = site.trim().toLowerCase();
  if (name === "__proto__" || !SITE_PATTERN.test(name)) return null;
  return name;
}

class PacingError extends Error {
  constructor(code) {
    super(code);
    this.name = "PacingError";
    this.code = code;
  }
}

/**
 * @param {object} [options]
 * @param {() => number} [options.now] clock in ms, for tests
 * @param {{startMinute: number, endMinute: number}} [options.hours]
 * @param {{min: number, max: number}} [options.gapMinutes]
 * @param {number|null} [options.hourlyLimit] null is no limit
 * @param {number} [options.maxSites]
 * @param {number} [options.busyTtlMinutes] how long a hold lasts after its last heartbeat; a job that
 *   keeps calling heartbeat() keeps the site however long it runs, and one that stops frees it
 * @param {boolean} [options.requireSettings] hours, gap and hourly limit must all be given (the
 *   wiring sets this, with the server's numbers); a missing one refuses instead of using a default
 */
export function createPacing(options = {}) {
  const now = options.now ?? Date.now;
  const hours = options.hours ?? {
    startMinute: DEFAULTS.startMinute,
    endMinute: DEFAULTS.endMinute,
  };
  const defaultsUsed = [];
  if (options.hours === undefined) defaultsUsed.push("hours");
  if (options.gapMinutes === undefined) defaultsUsed.push("gap");
  if (options.hourlyLimit === undefined) defaultsUsed.push("hourlyLimit");
  const settingsMissing =
    options.requireSettings === true && defaultsUsed.length > 0;
  const gapMin = clampMinutes(options.gapMinutes?.min, DEFAULTS.gapMin);
  const gapMax = clampMinutes(options.gapMinutes?.max, DEFAULTS.gapMax);
  const hourlyLimit = (() => {
    if (options.hourlyLimit === null) return null;
    if (options.hourlyLimit === undefined) return DEFAULTS.hourlyLimit;
    // Anything that is not a whole number refuses all work.
    if (!Number.isInteger(options.hourlyLimit) || options.hourlyLimit < 0)
      return 0;
    return Math.min(MAX_HOURLY_LIMIT, options.hourlyLimit);
  })();
  const maxSites = Number.isInteger(options.maxSites)
    ? Math.max(1, options.maxSites)
    : DEFAULTS.maxSites;
  const busyTtlMs =
    Math.min(
      240,
      Math.max(
        1,
        Number.isFinite(options.busyTtlMinutes)
          ? options.busyTtlMinutes
          : DEFAULTS.busyTtlMinutes,
      ),
    ) * MINUTE_MS;

  let nextLease = 0;

  /** @type {Map<string, {lease: number, busyUntil: number, serverBusyUntil: number, backoffUntil: number, lastPostAt: number, gapMs: number, posts: number[]}>} */
  const sites = new Map();
  // A 429 for a site we have no room to remember slows every new site down instead.
  let overflowUntil = 0;

  const recent = (entry, t) => {
    if (hourlyLimit === null) return 0;
    while (entry.posts.length > 0 && entry.posts[0] <= t - HOUR_MS)
      entry.posts.shift();
    return entry.posts.length;
  };

  const idle = (entry, t) =>
    entry.busyUntil <= t &&
    entry.serverBusyUntil <= t &&
    entry.backoffUntil <= t &&
    (entry.lastPostAt === 0 || t - entry.lastPostAt >= entry.gapMs) &&
    recent(entry, t) === 0;

  function hasRoom(name, t) {
    if (sites.has(name) || sites.size < maxSites) return true;
    for (const [key, entry] of sites) if (idle(entry, t)) sites.delete(key);
    return sites.size < maxSites;
  }

  function entryFor(name, t) {
    let entry = sites.get(name);
    if (!entry) {
      if (!hasRoom(name, t)) return null;
      entry = {
        lease: 0,
        busyUntil: 0,
        serverBusyUntil: 0,
        backoffUntil: 0,
        lastPostAt: 0,
        gapMs: gapMax * MINUTE_MS,
        posts: [],
      };
      sites.set(name, entry);
    }
    return entry;
  }

  function decide(site) {
    const name = normalizeSite(site);
    if (name === null) return { kind: "refuse", reason: "bad_site" };
    if (settingsMissing) return { kind: "refuse", reason: "settings_missing" };
    const t = now();
    if (!insideHours(t, hours.startMinute, hours.endMinute))
      return { kind: "refuse", reason: "outside_hours" };
    if (!hasRoom(name, t) && overflowUntil <= t)
      return { kind: "refuse", reason: "too_many_sites" };
    const entry = sites.get(name);
    if (hourlyLimit === 0) return { kind: "refuse", reason: "hourly_limit" };
    if (entry) {
      if (hourlyLimit !== null && recent(entry, t) >= hourlyLimit)
        return { kind: "refuse", reason: "hourly_limit" };
      if (entry.busyUntil > t || entry.serverBusyUntil > t)
        return { kind: "refuse", reason: "site_busy" };
    }
    const readyAt = Math.max(
      entry ? entry.lastPostAt + entry.gapMs : 0,
      entry ? entry.backoffUntil : 0,
      overflowUntil,
    );
    if (readyAt > t)
      return { kind: "wait", secs: Math.ceil((readyAt - t) / 1000) };
    return { kind: "allow" };
  }

  return {
    decide,
    insideHours,
    gapFor,

    /** True only when a job may start on this site now. */
    canStart: (site) => decide(site).kind === "allow",

    /**
     * Takes the site for one job and returns its lease. Throws, with the reason as its message,
     * when it may not. The hold lasts until finish(), or until busyTtlMinutes after the last
     * heartbeat().
     */
    start(site, { runId } = {}) {
      const d = decide(site);
      if (d.kind !== "allow") throw new PacingError(d.reason ?? "gap_wait");
      const t = now();
      const entry = entryFor(normalizeSite(site), t);
      if (!entry) throw new PacingError("too_many_sites");
      nextLease += 1;
      entry.lease = nextLease;
      entry.busyUntil = t + busyTtlMs;
      entry.gapMs = gapFor(runId, gapMin, gapMax);
      return entry.lease;
    },

    /**
     * The job is still alive: renew its hold. True only for the current holder
     * (its lease) while the hold has not lapsed; a job that lost the site, or
     * a late beat from an older job, gets false and must stop. Adds no memory.
     */
    heartbeat(site, lease) {
      const name = normalizeSite(site);
      const entry = name === null ? undefined : sites.get(name);
      if (!entry || entry.lease !== lease) return false;
      const t = now();
      if (entry.busyUntil <= t) return false;
      entry.busyUntil = t + busyTtlMs;
      return true;
    },

    /**
     * The job is over. Only the current holder (its lease) has any effect: a
     * post starts the gap and counts toward the hourly limit once, and the
     * lease is spent, so a replayed or late finish changes nothing. Called
     * with no options, or null, it does nothing and does not throw.
     */
    finish(site, options) {
      const { posted = false, lease } = options ?? {};
      // No lease, no effect: the wiring cannot forget it by accident.
      if (!Number.isSafeInteger(lease) || lease <= 0) return;
      const name = normalizeSite(site);
      const entry = name === null ? undefined : sites.get(name);
      // An older job ending late must not free a newer job's hold or count a post.
      if (!entry || lease !== entry.lease) return;
      const t = now();
      entry.busyUntil = 0;
      entry.lease = 0;
      if (posted === true) {
        entry.lastPostAt = t;
        if (hourlyLimit !== null && hourlyLimit > 0) {
          recent(entry, t);
          entry.posts.push(t);
          if (entry.posts.length > hourlyLimit)
            entry.posts.splice(0, entry.posts.length - hourlyLimit);
        }
      }
    },

    /**
     * The server's hold on the site (a 409) is over. It never frees a local
     * job: that takes finish() with the job's lease.
     */
    release(site) {
      const name = normalizeSite(site);
      const entry = name === null ? undefined : sites.get(name);
      if (!entry) return;
      entry.serverBusyUntil = 0;
    },

    /**
     * The server's answer wins. 429: wait for Retry-After (two hours at most;
     * a missing or bad value waits one minute). 409: another job holds the
     * site until released or the hold times out. Other statuses are ignored.
     */
    serverSaid(site, status, { retryAfterSecs } = {}) {
      if (status !== 429 && status !== 409) return;
      const name = normalizeSite(site);
      if (name === null) return;
      const t = now();
      const entry = entryFor(name, t);
      if (status === 409) {
        if (entry) entry.serverBusyUntil = t + busyTtlMs;
        else overflowUntil = Math.max(overflowUntil, t + busyTtlMs);
        return;
      }
      const wait =
        typeof retryAfterSecs === "number" &&
        Number.isFinite(retryAfterSecs) &&
        retryAfterSecs > 0
          ? Math.min(MAX_BACKOFF_MS, Math.ceil(retryAfterSecs * 1000))
          : DEFAULT_BACKOFF_MS;
      if (entry) entry.backoffUntil = Math.max(entry.backoffUntil, t + wait);
      else overflowUntil = Math.max(overflowUntil, t + wait);
    },

    /** Which of hours, gap and hourlyLimit fell back to a default because the caller gave none. */
    defaultsUsed: () => [...defaultsUsed],

    /** How many sites are remembered (never above maxSites). */
    size: () => sites.size,

    /** How many post times are remembered across all sites. */
    postsKept() {
      let n = 0;
      for (const entry of sites.values()) n += entry.posts.length;
      return n;
    },
  };
}
