// The per-screen string files: locales/ss-client/<file>.en.json load under client.<file> and
// locales/ss-admin/<file>.en.json under admin.<file>, so a screen task adds one new file and edits no shared JSON.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { buildCatalogue } from "../src/catalogue.ts";
import { readLocaleFiles } from "../src/files.node.ts";
import en from "../locales/en.json" with { type: "json" };
import { t } from "../src/index.ts";

const base = { signIn: { title: "Sign in" } };

test("t(client.terms.title) resolves from locales/ss-client/terms.en.json", () => {
  assert.equal(t("client.terms.title"), "The terms, in plain words");
});

test("a missing key under a per-screen prefix still throws missing translation", () => {
  assert.throws(() => t("client.terms.nope"), /^Error: missing translation: client\.terms\.nope$/);
  assert.throws(() => t("client.nofile.title"), /missing translation: client\.nofile\.title/);
});

test("the shared en.json keys still resolve beside the per-screen files", () => {
  assert.equal(t("signIn.title"), "Sign in");
});

test("ss-client files load under client.<file>, ss-admin files under admin.<file>", () => {
  const c = buildCatalogue(base, [
    { path: "ss-client/terms.en.json", json: { title: "Terms" } },
    { path: "ss-admin/settings-plans.en.json", json: { title: "Plans", rows: { one: "One" } } },
  ]);
  assert.deepEqual(c, {
    signIn: { title: "Sign in" },
    client: { terms: { title: "Terms" } },
    admin: { "settings-plans": { title: "Plans", rows: { one: "One" } } },
  });
});

test("two files with the same key prefix fail with duplicate locale file", () => {
  assert.throws(
    () =>
      buildCatalogue(base, [
        { path: "ss-client/terms.en.json", json: { title: "A" } },
        { path: "ss-client/terms.en.json", json: { title: "B" } },
      ]),
    /duplicate locale file: client\.terms/,
  );
});

test("names that differ only by letter case are the same prefix", () => {
  assert.throws(
    () =>
      buildCatalogue(base, [
        { path: "ss-client/terms.en.json", json: { title: "A" } },
        { path: "ss-client/Terms.en.json", json: { title: "B" } },
      ]),
    /duplicate locale file: client\.terms/,
  );
});

test("the same file name under client and admin is two prefixes, not a duplicate", () => {
  const c = buildCatalogue(base, [
    { path: "ss-client/payment.en.json", json: { title: "C" } },
    { path: "ss-admin/payment.en.json", json: { title: "A" } },
  ]) as { client: { payment: { title: string } }; admin: { payment: { title: string } } };
  assert.equal(c.client.payment.title, "C");
  assert.equal(c.admin.payment.title, "A");
});

test("a per-screen prefix that the shared en.json already owns is refused", () => {
  assert.throws(
    () => buildCatalogue({ client: { terms: { title: "X" } } }, [{ path: "ss-client/terms.en.json", json: { title: "Y" } }]),
    /duplicate locale file: client\.terms/,
  );
});

test("a bad file name, an unknown folder or a bad file body is refused", () => {
  const one = (p: string, json: unknown) => () => buildCatalogue(base, [{ path: p, json }]);
  assert.throws(one("ss-client/Terms.en.json", {}), /bad locale file name: ss-client\/Terms\.en\.json/);
  assert.throws(one("ss-client/terms.json", {}), /bad locale file name/);
  assert.throws(one("ss-client/terms.fr.json", {}), /bad locale file name/);
  assert.throws(one("ss-client/two_words.en.json", {}), /bad locale file name/);
  assert.throws(one("ss-other/terms.en.json", {}), /unknown locale folder: ss-other/);
  assert.throws(one("terms.en.json", {}), /bad locale file name/);
  assert.throws(one("ss-client/terms.en.json", []), /must hold a JSON object/);
  assert.throws(one("ss-client/terms.en.json", "x"), /must hold a JSON object/);
  assert.throws(one("ss-client/terms.en.json", { title: 3 }), /ss-client\/terms\.en\.json: title must be a string or a group/);
  assert.throws(one("ss-client/terms.en.json", { a: { b: null } }), /a\.b must be a string or a group/);
});

test("the Node file reader finds the real files and nothing else", () => {
  const files = readLocaleFiles();
  assert.ok(files.some((f) => f.path === "ss-client/terms.en.json"), "locales/ss-client/terms.en.json is read");
  assert.ok(
    files.every((f) => /^ss-(client|entrepreneur|admin)\/[a-z0-9-]+\.en\.json$/.test(f.path)),
    files.map((f) => f.path).join(", "),
  );
});

test("the Node file reader reads the folder it is given and skips dotfiles and other files", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "ss-locales-"));
  try {
    mkdirSync(path.join(dir, "ss-client"));
    writeFileSync(path.join(dir, "ss-client", "one.en.json"), '{"a":"b"}');
    writeFileSync(path.join(dir, "ss-client", ".gitkeep"), "");
    writeFileSync(path.join(dir, "ss-client", "notes.txt"), "x");
    writeFileSync(path.join(dir, "readme.md"), "x");
    assert.deepEqual(readLocaleFiles(dir), [{ path: "ss-client/one.en.json", json: { a: "b" } }]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("ss-admin/legacy.en.json puts its keys at the top level, names unchanged", () => {
  const c = buildCatalogue({ fields: { a: "A" } }, [
    { path: "ss-admin/legacy.en.json", json: { signIn: { title: "Sign in" }, addLead: { title: "Add lead" } } },
    { path: "ss-admin/leads.en.json", json: { title: "Leads" } },
  ]);
  assert.deepEqual(c, {
    fields: { a: "A" },
    signIn: { title: "Sign in" },
    addLead: { title: "Add lead" },
    admin: { leads: { title: "Leads" } },
  });
});

test("legacy keys may not repeat a shared key or take the client or admin prefix", () => {
  assert.throws(
    () => buildCatalogue({ fields: { a: "A" } }, [{ path: "ss-admin/legacy.en.json", json: { fields: { a: "B" } } }]),
    /duplicate locale file: fields/,
  );
  assert.throws(
    () => buildCatalogue({}, [{ path: "ss-admin/legacy.en.json", json: { client: { a: "B" } } }]),
    /client is reserved for per-screen files/,
  );
});

test("the real split: en.json holds the library keys only, the desktop screen keys are in ss-admin/legacy.en.json", () => {
  const legacy = readLocaleFiles().find((f) => f.path === "ss-admin/legacy.en.json");
  assert.ok(legacy, "locales/ss-admin/legacy.en.json is read");
  assert.deepEqual(Object.keys(en).sort(), ["fields", "frames", "lists", "shells", "status", "surfaces"]);
  // The admin-only library keys are in ss-admin/library.en.json, not in en.json.
  assert.equal((en as { shells: Record<string, unknown> }).shells.adminNav, undefined);
  assert.equal((en as { shells: Record<string, unknown> }).shells.settingsLayout, undefined);
  // The connection and computer badges are admin-only copy: they are in ss-admin/library.en.json, not en.json.
  const badges = ["connected", "notConnected", "checking", "online", "offline", "standingBy"];
  const enStatus = (en as unknown as { status: Record<string, unknown> }).status;
  for (const k of badges) assert.equal(enStatus[k], undefined, `status.${k} is not in en.json`);
  assert.deepEqual(Object.keys(enStatus).sort(), ["done", "needsAttention"]);
  assert.equal(t("status.connected"), "Connected");
  for (const key of Object.keys(legacy.json as object)) assert.ok(!(key in en), `${key} is in both files`);
  assert.equal(t("signIn.title"), "Sign in");
  assert.equal(t("addLead.optional").length > 0, true);
});

test("ss-admin/library.en.json is merged key by key into the shared groups, and a repeated leaf is refused", () => {
  const c = buildCatalogue({ shells: { brand: { name: "Signal Story" } } }, [
    { path: "ss-admin/library.en.json", json: { shells: { adminNav: { label: "Admin" } } } },
  ]);
  assert.deepEqual(c, { shells: { brand: { name: "Signal Story" }, adminNav: { label: "Admin" } } });
  assert.throws(
    () =>
      buildCatalogue({ shells: { adminNav: { label: "A" } } }, [
        { path: "ss-admin/library.en.json", json: { shells: { adminNav: { label: "B" } } } },
      ]),
    /duplicate locale file: shells\.adminNav\.label/,
  );
  assert.throws(
    () => buildCatalogue({}, [{ path: "ss-admin/library.en.json", json: { admin: { a: "B" } } }]),
    /admin is reserved for per-screen files/,
  );
});

test("the real library split: AdminNav and SettingsLayout keys resolve, from ss-admin/library.en.json", () => {
  assert.equal(t("shells.adminNav.label"), "Admin");
  assert.ok(t("shells.settingsLayout.title").length > 0);
  assert.ok(readLocaleFiles().some((f) => f.path === "ss-admin/library.en.json"));
});

test("ss-entrepreneur files load under entrepreneur.<file>: two files merge into one catalogue", () => {
  const c = buildCatalogue(base, [
    { path: "ss-entrepreneur/a.en.json", json: { title: "A", rows: { one: "One" } } },
    { path: "ss-entrepreneur/b.en.json", json: { title: "B" } },
  ]);
  assert.deepEqual(c, {
    signIn: { title: "Sign in" },
    entrepreneur: { a: { title: "A", rows: { one: "One" } }, b: { title: "B" } },
  });
});

test("two ss-entrepreneur files for one prefix fail naming both file names", () => {
  assert.throws(
    () =>
      buildCatalogue(base, [
        { path: "ss-entrepreneur/calls.en.json", json: { title: "A" } },
        { path: "ss-entrepreneur/Calls.en.json", json: { title: "B" } },
      ]),
    /duplicate locale file: entrepreneur\.calls \(ss-entrepreneur\/calls\.en\.json and ss-entrepreneur\/Calls\.en\.json\)/,
  );
  assert.throws(
    () =>
      buildCatalogue({ entrepreneur: { calls: { title: "X" } } }, [
        { path: "ss-entrepreneur/calls.en.json", json: { title: "Y" } },
      ]),
    /duplicate locale file: entrepreneur\.calls \(ss-entrepreneur\/calls\.en\.json and en\.json\)/,
  );
});

test("the same file name under client, entrepreneur and admin is three prefixes, not a duplicate", () => {
  const c = buildCatalogue(base, [
    { path: "ss-client/alerts.en.json", json: { title: "C" } },
    { path: "ss-entrepreneur/alerts.en.json", json: { title: "E" } },
    { path: "ss-admin/alerts.en.json", json: { title: "A" } },
  ]) as Record<string, { alerts: { title: string } }>;
  assert.deepEqual([c.client?.alerts.title, c.entrepreneur?.alerts.title, c.admin?.alerts.title], ["C", "E", "A"]);
});

test("entrepreneur is a reserved prefix for the admin legacy and library files", () => {
  assert.throws(
    () => buildCatalogue({}, [{ path: "ss-admin/legacy.en.json", json: { entrepreneur: { a: "B" } } }]),
    /entrepreneur is reserved for per-screen files/,
  );
  assert.throws(
    () => buildCatalogue({}, [{ path: "ss-admin/library.en.json", json: { entrepreneur: { a: "B" } } }]),
    /entrepreneur is reserved for per-screen files/,
  );
});
