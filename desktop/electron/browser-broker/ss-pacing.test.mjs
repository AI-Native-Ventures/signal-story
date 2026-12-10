import assert from "node:assert/strict";
import test from "node:test";
import { createPacing, gapFor, insideHours } from "./ss-pacing.mjs";

const MIN = 60_000;
// 10:00 in Johannesburg, inside 08:00 to 18:00.
const T0 = Date.parse("2026-12-10T08:00:00Z");
function clock(start = T0) {
  const c = { t: start, now: () => c.t, advance: (ms) => (c.t += ms) };
  return c;
}
const pacingAt = (c, extra = {}) =>
  createPacing({ now: c.now, gapMinutes: { min: 3, max: 3 }, ...extra });

test("pacing: a second job on a busy site waits; hours", () => {
  const pacing = pacingAt(clock());
  assert.equal(pacing.canStart("meta"), true);
  pacing.start("meta");
  assert.equal(pacing.canStart("meta"), false);
  assert.equal(pacing.insideHours("2026-12-10T05:59:00Z", 480, 1080), false); // 07:59 SAST
  assert.equal(pacing.insideHours("2026-12-10T06:00:00Z", 480, 1080), true); // 08:00
  assert.equal(pacing.insideHours("2026-12-10T15:59:00Z", 480, 1080), true); // 17:59
  assert.equal(pacing.insideHours("2026-12-10T16:00:00Z", 480, 1080), false); // 18:00
});

test("hours match the server: Johannesburg time, wrap, empty and bad windows", () => {
  assert.equal(insideHours("2026-12-10T22:30:00Z", 480, 1080), false); // 00:30 next day
  assert.equal(insideHours("2026-12-10T22:30:00Z", 1320, 360), true); // wraps midnight
  assert.equal(insideHours("2026-12-10T08:00:00Z", 600, 600), false);
  assert.equal(insideHours("2026-12-10T08:00:00Z", 0, 1441), false);
  assert.equal(insideHours("2026-12-10T08:00:00Z", 1500, 1600), false);
  assert.equal(insideHours("2026-12-10T08:00:00Z", 0, 1440), true);
  for (const bad of [undefined, null, "not a date", Number.NaN, {}])
    assert.equal(insideHours(bad, 0, 1440), false, String(bad));
  assert.equal(insideHours("2026-12-10T08:00:00Z", "480", 1080), false);
  assert.equal(insideHours("2026-12-10T08:00:00Z", 480.5, 1080), false);
  // A number is a millisecond instant, a Date works too.
  assert.equal(
    insideHours(Date.parse("2026-12-10T08:00:00Z"), 480, 1080),
    true,
  );
  assert.equal(insideHours(new Date("2026-12-10T08:00:00Z"), 480, 1080), true);
});

test("outside the hours nothing starts", () => {
  const c = clock(Date.parse("2026-12-10T05:59:00Z"));
  const pacing = pacingAt(c);
  assert.equal(pacing.canStart("meta"), false);
  assert.deepEqual(pacing.decide("meta"), {
    kind: "refuse",
    reason: "outside_hours",
  });
  assert.throws(() => pacing.start("meta"), /outside_hours/);
  c.advance(MIN);
  assert.equal(pacing.canStart("meta"), true);
});

test("the gap after a post is waited out, rounded up to whole seconds", () => {
  const c = clock();
  const pacing = pacingAt(c);
  const lease = pacing.start("meta");
  pacing.finish("meta", { posted: true, lease });
  c.advance(2 * MIN);
  assert.deepEqual(pacing.decide("meta"), { kind: "wait", secs: 60 });
  c.advance(59_500);
  assert.deepEqual(pacing.decide("meta"), { kind: "wait", secs: 1 });
  assert.equal(pacing.canStart("meta"), false);
  c.advance(500);
  assert.deepEqual(pacing.decide("meta"), { kind: "allow" });
  assert.equal(pacing.canStart("meta"), true);
});

test("a job that posted nothing leaves no gap", () => {
  const pacing = pacingAt(clock());
  const lease = pacing.start("meta");
  pacing.finish("meta", { posted: false, lease });
  assert.equal(pacing.canStart("meta"), true);
});

test("sites are paced one by one", () => {
  const pacing = pacingAt(clock());
  pacing.start("meta");
  assert.equal(pacing.canStart("google"), true);
  pacing.start("google");
  assert.equal(pacing.canStart("meta"), false);
});

test("the hourly limit counts posts in the last hour only", () => {
  const c = clock();
  const pacing = pacingAt(c, {
    hourlyLimit: 2,
    gapMinutes: { min: 0, max: 0 },
  });
  for (let i = 0; i < 2; i++) {
    const lease = pacing.start("meta");
    pacing.finish("meta", { posted: true, lease });
    c.advance(MIN);
  }
  assert.deepEqual(pacing.decide("meta"), {
    kind: "refuse",
    reason: "hourly_limit",
  });
  c.advance(58 * MIN + 1); // the first post is now over an hour old
  assert.equal(pacing.canStart("meta"), true);
  const unlimited = pacingAt(clock(), {
    hourlyLimit: null,
    gapMinutes: { min: 0, max: 0 },
  });
  for (let i = 0; i < 300; i++) {
    const lease = unlimited.start("meta");
    unlimited.finish("meta", { posted: true, lease });
  }
});

test("a zero hourly limit allows nothing", () => {
  assert.equal(pacingAt(clock(), { hourlyLimit: 0 }).canStart("meta"), false);
});

test("the checks run in the server's order: hours, hourly limit, busy, gap", () => {
  const c = clock(Date.parse("2026-12-10T05:00:00Z"));
  const pacing = pacingAt(c, { hourlyLimit: 0 });
  assert.equal(pacing.decide("meta").reason, "outside_hours");
  c.advance(4 * 60 * MIN);
  assert.equal(pacing.decide("meta").reason, "hourly_limit");
});

test("the server's 429 is obeyed until its Retry-After", () => {
  const c = clock();
  const pacing = pacingAt(c);
  pacing.serverSaid("meta", 429, { retryAfterSecs: 90 });
  assert.deepEqual(pacing.decide("meta"), { kind: "wait", secs: 90 });
  c.advance(89_000);
  assert.equal(pacing.canStart("meta"), false);
  c.advance(1_000);
  assert.equal(pacing.canStart("meta"), true);
});

test("a 429 with no or bad Retry-After still waits, and never forever", () => {
  for (const retry of [undefined, -5, Number.NaN, "soon", 0]) {
    const c = clock();
    const pacing = pacingAt(c);
    pacing.serverSaid("meta", 429, { retryAfterSecs: retry });
    assert.equal(pacing.canStart("meta"), false, String(retry));
    c.advance(24 * 60 * MIN);
    assert.equal(pacing.canStart("meta"), true, String(retry));
  }
  const c = clock();
  const pacing = pacingAt(c);
  pacing.serverSaid("meta", 429, { retryAfterSecs: 10 ** 9 });
  assert.equal(pacing.decide("meta").kind, "wait");
  assert.ok(pacing.decide("meta").secs <= 120 * 60, "capped at two hours");
});

test("the server's 409 means another job holds the site", () => {
  const c = clock();
  const pacing = pacingAt(c);
  pacing.serverSaid("meta", 409);
  assert.deepEqual(pacing.decide("meta"), {
    kind: "refuse",
    reason: "site_busy",
  });
  assert.throws(() => pacing.start("meta"), /site_busy/);
  pacing.release("meta");
  assert.equal(pacing.canStart("meta"), true);
});

test("other statuses are not the server's pacing answers", () => {
  const pacing = pacingAt(clock());
  for (const s of [200, 500, 404, undefined, "429"])
    pacing.serverSaid("meta", s);
  assert.equal(pacing.canStart("meta"), true);
});

test("a crashed job cannot hold a site for ever", () => {
  const c = clock();
  const pacing = pacingAt(c, { busyTtlMinutes: 30 });
  pacing.start("meta");
  c.advance(29 * MIN);
  assert.equal(pacing.canStart("meta"), false);
  c.advance(2 * MIN);
  assert.equal(pacing.canStart("meta"), true);
});

test("finish and release on a site nobody started are harmless", () => {
  const pacing = pacingAt(clock());
  pacing.finish("never", { posted: true, lease: 1 });
  pacing.release("never");
  assert.equal(pacing.size(), 0, "a stray finish adds no memory");
});

test("a site name that is not plain asks nothing and starts nothing", () => {
  const pacing = pacingAt(clock());
  for (const bad of [
    "",
    " ",
    undefined,
    null,
    42,
    {},
    "a".repeat(101),
    "me\nta",
    "__proto__",
  ]) {
    assert.equal(pacing.canStart(bad), false, String(bad));
    assert.throws(() => pacing.start(bad), /bad_site/);
  }
  assert.equal(pacing.canStart(" Meta "), true, "case and outer spaces");
  pacing.start("META");
  assert.equal(pacing.canStart("meta"), false);
});

const ALL_DAY = { startMinute: 0, endMinute: 1440 };

test("memory stays bounded however many sites and posts there are", () => {
  const c = clock();
  const pacing = pacingAt(c, { maxSites: 8, hourlyLimit: 5, hours: ALL_DAY });
  for (let i = 0; i < 1000; i++) {
    const site = `site-${i}`;
    if (!pacing.canStart(site)) {
      c.advance(10 * MIN);
      continue;
    }
    const lease = pacing.start(site);
    pacing.finish(site, { posted: true, lease });
    c.advance(MIN);
  }
  assert.ok(pacing.size() <= 8, `size ${pacing.size()}`);
  const steady = pacingAt(c, { hourlyLimit: 5, hours: ALL_DAY });
  for (let i = 0; i < 10_000; i++) {
    const lease = steady.start("steady");
    steady.finish("steady", { posted: true, lease });
    c.advance(13 * MIN);
  }
  assert.ok(steady.postsKept() <= 5, `kept ${steady.postsKept()}`);
});

test("when every slot is held, a new site is refused, not squeezed in", () => {
  const pacing = pacingAt(clock(), { maxSites: 2 });
  const leaseA = pacing.start("a");
  pacing.start("b");
  assert.equal(pacing.canStart("c"), false);
  assert.deepEqual(pacing.decide("c"), {
    kind: "refuse",
    reason: "too_many_sites",
  });
  pacing.finish("a", { posted: false, lease: leaseA });
  assert.equal(pacing.canStart("c"), true);
});

test("no timers are used", () => {
  const before = process
    .getActiveResourcesInfo()
    .filter((r) => r === "Timeout");
  const pacing = pacingAt(clock());
  for (let i = 0; i < 50; i++) {
    pacing.start(`s${i}`);
    pacing.serverSaid(`s${i}`, 429, { retryAfterSecs: 5 });
  }
  const after = process.getActiveResourcesInfo().filter((r) => r === "Timeout");
  assert.equal(after.length, before.length);
});

test("the gap for a run matches the server's numbers", () => {
  const id = (n) =>
    `00000000-0000-0000-0000-${n.toString(16).padStart(12, "0")}`;
  // Computed from a standalone copy of the crate's gap_for arithmetic (see the report), not from the crate.
  assert.equal(gapFor(id(0), 2, 5), 120_000);
  assert.equal(gapFor(id(1), 2, 5), 218_000);
  assert.equal(gapFor(id(7), 2, 5), 177_000);
  assert.equal(gapFor(id(1000), 2, 5), 270_000);
  assert.equal(gapFor("01234567-89ab-cdef-fedc-ba9876543210", 2, 5), 164_000);
  assert.equal(gapFor(id(7), 5, 2), 177_000, "swapped bounds");
  assert.equal(gapFor(id(7), 3, 3), 180_000);
  assert.equal(gapFor("ffffffff-ffff-ffff-ffff-ffffffffffff", 0, 120), 548_000);
  for (const bad of ["", "nope", undefined, 5, "0123"])
    assert.equal(
      gapFor(bad, 2, 5),
      300_000,
      `unreadable id takes the longest gap: ${bad}`,
    );
});

test("a run's own gap is used after its post", () => {
  const c = clock();
  const pacing = createPacing({ now: c.now, gapMinutes: { min: 2, max: 5 } });
  const runId = "00000000-0000-0000-0000-000000000001"; // 218 s
  const lease = pacing.start("meta", { runId });
  pacing.finish("meta", { posted: true, lease });
  assert.deepEqual(pacing.decide("meta"), { kind: "wait", secs: 218 });
});

test("a replayed finish counts one post, never a burst", () => {
  const pacing = pacingAt(clock(), { hourlyLimit: 3 });
  const lease = pacing.start("meta");
  for (let i = 0; i < 1000; i++) pacing.finish("meta", { posted: true, lease });
  assert.equal(pacing.postsKept(), 1, "the lease is spent after the first");
});

test("finish with null or no options returns cleanly", () => {
  const pacing = pacingAt(clock(), { hourlyLimit: 3 });
  const lease = pacing.start("meta");
  assert.doesNotThrow(() => pacing.finish("meta", null));
  assert.doesNotThrow(() => pacing.finish("meta"));
  assert.doesNotThrow(() => pacing.finish(null, null));
  assert.equal(pacing.canStart("meta"), false, "still held");
  assert.equal(pacing.heartbeat("meta", lease), true, "lease still valid");
});

test("a post counts only with the valid current lease", () => {
  const c = clock();
  const pacing = pacingAt(c, { hours: ALL_DAY, hourlyLimit: 5 });
  const first = pacing.start("meta");
  c.advance(31 * MIN); // lapses
  const second = pacing.start("meta");
  // Late finish of the old job: no post, and the new hold stays.
  pacing.finish("meta", { posted: true, lease: first });
  assert.equal(pacing.postsKept(), 0);
  assert.equal(pacing.canStart("meta"), false);
  // A wrong lease and an unknown site count nothing.
  pacing.finish("meta", { posted: true, lease: second + 1 });
  pacing.finish("other", { posted: true, lease: second });
  assert.equal(pacing.postsKept(), 0);
  pacing.finish("meta", { posted: true, lease: second });
  assert.equal(pacing.postsKept(), 1);
  // A spent lease cannot beat or finish again.
  assert.equal(pacing.heartbeat("meta", second), false);
  pacing.finish("meta", { posted: true, lease: second });
  assert.equal(pacing.postsKept(), 1);
});

test("a long job keeps its site while it beats, for hours, on a fake clock", () => {
  const c = clock();
  const pacing = pacingAt(c, { busyTtlMinutes: 30, hours: ALL_DAY });
  const lease = pacing.start("meta");
  for (let minute = 5; minute <= 3 * 60; minute += 5) {
    c.advance(5 * MIN);
    assert.equal(pacing.heartbeat("meta", lease), true, `beat at ${minute}`);
    assert.equal(pacing.canStart("meta"), false, `a second job at ${minute}`);
    assert.throws(() => pacing.start("meta"), /site_busy/);
  }
  assert.equal(pacing.size(), 1, "the beats add no memory");
});

test("the hold lapses only when the beats stop", () => {
  const c = clock();
  const pacing = pacingAt(c, { busyTtlMinutes: 30, hours: ALL_DAY });
  const lease = pacing.start("meta");
  c.advance(25 * MIN);
  assert.equal(pacing.heartbeat("meta", lease), true);
  c.advance(25 * MIN); // 50 minutes in, 25 after the last beat
  assert.equal(pacing.canStart("meta"), false);
  c.advance(6 * MIN); // 31 minutes after the last beat
  assert.equal(pacing.canStart("meta"), true);
  assert.equal(
    pacing.heartbeat("meta", lease),
    false,
    "a late beat cannot take it back",
  );
});

test("a late beat from an old job cannot renew a new job's hold", () => {
  const c = clock();
  const pacing = pacingAt(c, { busyTtlMinutes: 30, hours: ALL_DAY });
  const first = pacing.start("meta");
  c.advance(31 * MIN);
  const second = pacing.start("meta");
  assert.notEqual(first, second);
  assert.equal(pacing.heartbeat("meta", first), false);
  c.advance(29 * MIN);
  assert.equal(pacing.heartbeat("meta", first), false);
  c.advance(2 * MIN); // the second job never beat: it has lapsed
  assert.equal(pacing.canStart("meta"), true);
  // And the old job ending late does not free the new job's hold.
  const third = pacing.start("meta");
  pacing.finish("meta", { posted: false, lease: first });
  assert.equal(pacing.canStart("meta"), false);
  pacing.finish("meta", { posted: false, lease: third });
  assert.equal(pacing.canStart("meta"), true);
});

test("the hold is released at job end", () => {
  const c = clock();
  const pacing = pacingAt(c, { hours: ALL_DAY });
  const lease = pacing.start("meta");
  pacing.finish("meta", { posted: false, lease });
  assert.equal(pacing.canStart("meta"), true);
  assert.equal(
    pacing.heartbeat("meta", lease),
    false,
    "nothing to beat after the end",
  );
});

test("a beat for a site nobody holds, or a bad site, does nothing", () => {
  const pacing = pacingAt(clock());
  assert.equal(pacing.heartbeat("meta", 1), false);
  assert.equal(pacing.heartbeat(42, 1), false);
  assert.equal(pacing.size(), 0);
});

test("a beat does not extend the server's own hold or backoff", () => {
  const c = clock();
  const pacing = pacingAt(c, { hours: ALL_DAY });
  const lease = pacing.start("meta");
  pacing.serverSaid("meta", 429, { retryAfterSecs: 600 });
  pacing.finish("meta", { posted: false, lease });
  c.advance(5 * MIN);
  assert.equal(pacing.canStart("meta"), false);
  c.advance(5 * MIN + 1);
  assert.equal(pacing.canStart("meta"), true);
});

test("settings can be required, so a missing one refuses instead of using a default", () => {
  const c = clock();
  const strict = createPacing({ now: c.now, requireSettings: true });
  assert.deepEqual(strict.decide("meta"), {
    kind: "refuse",
    reason: "settings_missing",
  });
  assert.deepEqual(strict.defaultsUsed(), ["hours", "gap", "hourlyLimit"]);
  const full = createPacing({
    now: c.now,
    requireSettings: true,
    hours: { startMinute: 480, endMinute: 1080 },
    gapMinutes: { min: 2, max: 5 },
    hourlyLimit: 20,
  });
  assert.equal(full.canStart("meta"), true);
  assert.deepEqual(full.defaultsUsed(), []);
  const loose = createPacing({ now: c.now });
  assert.deepEqual(loose.defaultsUsed(), ["hours", "gap", "hourlyLimit"]);
  assert.equal(loose.canStart("meta"), true);
  // An explicit null limit is a setting, not a missing one.
  assert.deepEqual(
    createPacing({ now: c.now, hourlyLimit: null }).defaultsUsed(),
    ["hours", "gap"],
  );
});

test("no lease, no effect: finish and heartbeat without one change nothing", () => {
  const c = clock();
  const pacing = pacingAt(c, { hours: ALL_DAY, hourlyLimit: 5 });
  const lease = pacing.start("meta");
  for (const bad of [undefined, null, "1", 0, -1, 1.5, Number.NaN, {}]) {
    pacing.finish("meta", { posted: true, lease: bad });
    assert.equal(pacing.heartbeat("meta", bad), false, String(bad));
  }
  pacing.finish("meta", { posted: true });
  pacing.finish("meta");
  assert.equal(pacing.canStart("meta"), false, "the hold is still there");
  assert.equal(pacing.postsKept(), 0, "no post was counted");
  c.advance(31 * MIN);
  assert.equal(pacing.canStart("meta"), true, "it lapses only by silence");
  assert.equal(pacing.heartbeat("meta", lease), false);
});

test("a wrong lease frees nothing, and release only clears the server's hold", () => {
  const c = clock();
  const pacing = pacingAt(c, { hours: ALL_DAY });
  const lease = pacing.start("meta");
  pacing.finish("meta", { posted: false, lease: lease + 1 });
  assert.equal(pacing.canStart("meta"), false);
  pacing.release("meta");
  assert.equal(
    pacing.canStart("meta"),
    false,
    "release does not free a local job",
  );
  pacing.finish("meta", { posted: false, lease });
  assert.equal(pacing.canStart("meta"), true);
});

test("a spent lease cannot be replayed as lease 0 or with no lease", () => {
  const pacing = pacingAt(clock(), { hourlyLimit: 5 });
  const lease = pacing.start("meta");
  pacing.finish("meta", { posted: true, lease });
  for (const bad of [0, undefined, null, -0])
    pacing.finish("meta", { posted: true, lease: bad });
  assert.equal(pacing.postsKept(), 1);
});
