// Phase 6 rows for the Needs a person screen: a browser, trust or stand-in ask becomes a NeedsRowVm, and the who filter and
// the tab counts take those rows in. Each test fails if the mapping is changed (a wrong kind, owner, tab or count).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { t } from "@signal-story/i18n";
import {
  mapP6Ask,
  P6_LABEL_KEYS,
  p6WhoCounts,
  withP6Rows,
} from "./p6RowKinds.ts";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(here, "../../../../ui-refs/fixtures/admin/Needs.json"),
    "utf8",
  ),
);

// Stand-in words: the real ones come from the string catalogue when the wiring task binds them.
const words = {
  signalStory: "Signal Story",
  kindLabel: {
    browser_approval: {
      schedule_posts: "SCHEDULE",
      answer_review: "REVIEW",
    },
    browser_check_failed: "CHECK FAILED",
    trust_ready: "READY",
    stand_in_handoff: "HANDED",
  },
  checkName: {
    page: "PAGE",
    words_and_picture: "WORDS",
    not_there_already: "NOT THERE",
  },
  trustSummary: (approvals) => `${approvals} clean`,
};

const browser = {
  kind: "browser_approval",
  askId: "ask-1",
  approvalKind: "schedule_posts",
  site: "Meta Business Suite",
  client: "Sunrise Upholstery",
  ageSeconds: 2 * 3600,
};
const failed = {
  kind: "browser_check_failed",
  askId: "ask-2",
  site: "Google Business Profile",
  client: "Kasi Coals",
  failedCheck: "page",
  ageSeconds: 86400,
};
const trust = {
  kind: "trust_ready",
  askId: "ask-3",
  approvalType: "preview_send",
  typeLabel: "Send a preview",
  record: { approvals: 22, changed: 0, undone: 0, complaints: 0 },
  ageSeconds: 3600,
};
const standIn = {
  kind: "stand_in_handoff",
  askId: "ask-4",
  approvalId: "appr-9",
  approvalLabel: "Daily list",
  client: null,
  standIn: { id: "adm-2", name: "Naledi" },
  ageSeconds: 8 * 86400,
};

test("a browser approval becomes a Signal Story row with its own kind and label", () => {
  assert.deepEqual(mapP6Ask(browser, words), {
    id: "ask-1",
    kind: "browser_approval",
    kindLabel: "SCHEDULE",
    tone: "info",
    age: "2 hours",
    name: "Sunrise Upholstery",
    summary: "Meta Business Suite",
    owner: { name: "Signal Story", entrepreneur: false },
  });
  assert.equal(
    mapP6Ask({ ...browser, approvalKind: "answer_review" }, words).kindLabel,
    "REVIEW",
  );
});

test("a failed browser check is an attention row that names the check", () => {
  assert.deepEqual(mapP6Ask(failed, words), {
    id: "ask-2",
    kind: "browser_check_failed",
    kindLabel: "CHECK FAILED",
    tone: "attention",
    age: "1 day",
    name: "Kasi Coals",
    summary: "Google Business Profile, PAGE",
    owner: { name: "Signal Story", entrepreneur: false },
  });
});

test("a trust question is a trust_ready row, never a browser or stand-in kind", () => {
  const row = mapP6Ask(trust, words);
  assert.equal(row.kind, "trust_ready");
  assert.equal(row.kindLabel, "READY");
  assert.equal(row.name, "Send a preview");
  assert.equal(row.summary, "22 clean");
  assert.equal(row.age, "1 hour");
  assert.deepEqual(row.owner, { name: "Signal Story", entrepreneur: false });
});

test("a stand-in handoff is held by the named stand-in, a person at Signal Story", () => {
  const row = mapP6Ask(standIn, words);
  assert.equal(row.kind, "stand_in_handoff");
  assert.equal(row.kindLabel, "HANDED");
  assert.equal(row.name, "Daily list");
  assert.equal(row.summary, "Daily list");
  assert.equal(row.age, "8 days");
  assert.deepEqual(row.owner, { name: "Naledi", entrepreneur: false });
  assert.equal(
    mapP6Ask({ ...standIn, client: "Jozi Glass" }, words).name,
    "Jozi Glass",
  );
});

test("an unknown ask kind is refused, not drawn", () => {
  assert.throws(() => mapP6Ask({ ...browser, kind: "mystery" }, words));
});

test("the who filter counts rows by owner", () => {
  const rows = [
    mapP6Ask(browser, words),
    mapP6Ask(standIn, words),
    {
      ...mapP6Ask(trust, words),
      owner: { name: "Thabo M.", entrepreneur: true },
    },
  ];
  assert.deepEqual(p6WhoCounts(rows), {
    everyone: 3,
    signal_story: 2,
    entrepreneurs: 1,
  });
});

test("Phase 6 rows add to the counts and show only under All", () => {
  const rows = [browser, failed, trust, standIn].map((a) => mapP6Ask(a, words));
  const vm = withP6Rows(fixture, rows);
  assert.equal(vm.needsAPerson, 9);
  assert.deepEqual(vm.tabs, [
    { tab: "all", count: 9 },
    { tab: "chats", count: 2 },
    { tab: "domains", count: 1 },
    { tab: "previews", count: 1 },
    { tab: "queries", count: 1 },
  ]);
  assert.deepEqual(vm.filters, [
    { who: "everyone", count: 9 },
    { who: "signal_story", count: 8 },
    { who: "entrepreneurs", count: 1 },
  ]);
  assert.deepEqual(
    vm.rows.map((r) => r.id),
    [...fixture.rows.map((r) => r.id), "ask-1", "ask-2", "ask-3", "ask-4"],
  );
});

test("other tabs and the entrepreneurs filter keep the server's rows", () => {
  const rows = [browser, trust].map((a) => mapP6Ask(a, words));
  const chats = withP6Rows({ ...fixture, tab: "chats" }, rows);
  assert.equal(chats.rows.length, fixture.rows.length);
  const theirs = withP6Rows({ ...fixture, who: "entrepreneurs" }, rows);
  assert.equal(theirs.rows.length, fixture.rows.length);
  assert.deepEqual(
    theirs.tabs.find((x) => x.tab === "all"),
    { tab: "all", count: 7 },
  );
});

test("the labels that already exist in the catalogue resolve", () => {
  for (const key of Object.values(P6_LABEL_KEYS).flat()) {
    if (key !== null) assert.ok(t(key).length > 0, key);
  }
});
