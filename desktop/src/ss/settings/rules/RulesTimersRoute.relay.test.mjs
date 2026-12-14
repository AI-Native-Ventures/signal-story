// P6-T58 against the REAL relay: the real buzz-relay binary on a local Postgres, the real typed client signing every request
// (NIP-98) with a device key it registered through the real email-link sign-in, and the real screen over it. It proves
// what the fake relay cannot: that the routes, shapes, versions and error bodies the page reads are the ones the relay sends.
//
//   SS_E2E_RELAY_BIN=<buzz-relay> SS_E2E_DATABASE_URL=<empty database> node ... --test RulesTimersRoute.relay.test.mjs
//
// Without those two variables every test here is skipped (the file runs in the ordinary desktop test lane too).
// Test endpoints, a throwaway Postgres and the address ada@example.test only. No Keychain, no app launch.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { sha256 } from "@noble/hashes/sha2.js";
import { finalizeEvent } from "nostr-tools/pure";
import { createSsApi } from "../../api/client.ts";
import { startLocalRelay } from "../../../../tests/helpers/ssRelay.ts";

const enabled = Boolean(
  process.env.SS_E2E_RELAY_BIN && process.env.SS_E2E_DATABASE_URL,
);
const skip = enabled ? false : "needs SS_E2E_RELAY_BIN and SS_E2E_DATABASE_URL";

const require = createRequire(import.meta.url);
const { schnorr } = createRequire(require.resolve("nostr-tools"))(
  "@noble/curves/secp256k1.js",
);
const hex = (bytes) => Buffer.from(bytes).toString("hex");

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
let relay;
let first;
let second;
before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  if (enabled) {
    relay = await startLocalRelay({
      adminEmail: "ada@example.test",
      adminName: "Ada",
    });
    relay.addAdmin("admin2@example.test", "Second admin");
    // One computer for each admin: a link may be asked for once every 30 seconds for an address.
    first = await signIn("ada@example.test");
    second = await signIn("admin2@example.test");
  }
});
afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});
after(async () => {
  dom.window.close();
  await relay?.stop();
});

/** Signs in as ada the way the app does: email link, then a device key signs the token. Returns the typed client. */
async function signIn(email) {
  const secret = randomBytes(32);
  const devicePubkey = hex(schnorr.getPublicKey(secret));
  const api = createSsApi({
    baseUrl: relay.url,
    sign: async ({ kind, content, tags }) =>
      finalizeEvent(
        { kind, content, tags, created_at: Math.floor(Date.now() / 1000) },
        secret,
      ),
  });
  await api.requestLink(email);
  let mail;
  for (let tries = 0; tries < 40; tries += 1) {
    try {
      mail = await relay.lastMail(email);
      break;
    } catch {
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
  }
  const token = new URL(mail.link).searchParams.get("t");
  const signature = hex(
    schnorr.sign(
      sha256(new TextEncoder().encode(`signalstory-auth:${token}`)),
      secret,
    ),
  );
  await api.exchange({
    token,
    devicePubkey,
    deviceName: "Test computer",
    platform: "macos",
    signature,
  });
  return api;
}

const changedRows = () => {
  const out = spawnSync(
    "psql",
    [
      process.env.SS_E2E_DATABASE_URL,
      "-At",
      "-c",
      "select detail::text from audit_log where action = 'setting.changed' order by id",
    ],
    { encoding: "utf8" },
  );
  assert.equal(out.status, 0, out.stderr);
  return out.stdout
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line));
};

const HOURS = "Hours before an entrepreneur gets the call";
const FROM = "Sending hours, from";
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

async function show(api) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { RulesTimersRoute } = await import("./RulesTimersRoute.tsx");
  rtl.render(createElement(RulesTimersRoute, { api }));
  await rtl.waitFor(() =>
    rtl.screen.getByRole("heading", { name: "Rules and timers" }),
  );
  return rtl;
}
const press = (t, element) =>
  t.act(async () => {
    t.fireEvent.click(element);
    await flush();
  });
const type = (t, name, value) =>
  t.fireEvent.change(t.screen.getByRole("textbox", { name }), {
    target: { value },
  });
const field = (t, name) => t.screen.getByRole("textbox", { name });
const save = (t) => t.screen.getByRole("button", { name: "Save changes" });
const bar = (t) => t.screen.queryByText("You have changes that are not saved.");

test("real relay: the page loads the quiet and free previews sections from the relay's own list", {
  skip,
}, async () => {
  const api = first;
  const t = await show(api);
  const titles = t.screen
    .getAllByRole("heading", { level: 2 })
    .map((h) => h.textContent)
    .filter((text) => text !== "Rules and timers");
  assert.ok(titles.includes("When an owner goes quiet"), titles.join(" | "));
  assert.ok(titles.includes("Free previews from the website"));
  assert.equal(field(t, HOURS).value, "72", "the relay's default");
});

test("real relay: change quiet hours and sending hours, Save once, reload: both persist, two setting.changed rows", {
  skip,
}, async () => {
  const api = first;
  const t = await show(api);
  const before = changedRows().length;
  // Ada may change sending rules, so the field must be on the page: typing into it unconditionally
  // is what makes a missing or broken Sending section fail here instead of passing with one row.
  assert.ok(t.screen.getByRole("textbox", { name: FROM }));
  type(t, HOURS, "48");
  type(t, FROM, "09:00");
  await press(t, save(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  const rows = changedRows().slice(before);
  assert.equal(rows.length, 2, JSON.stringify(rows));
  const byKey = Object.fromEntries(rows.map((r) => [r.key, r]));
  assert.deepEqual(Object.keys(byKey).sort(), [
    "outreach.ignored_hours",
    "outreach.send_start",
  ]);
  assert.equal(byKey["outreach.ignored_hours"].from, 72);
  assert.equal(byKey["outreach.ignored_hours"].to, 48);
  assert.equal(byKey["outreach.send_start"].from, "08:00");
  assert.equal(byKey["outreach.send_start"].to, "09:00");
  t.cleanup();
  const again = await show(api);
  assert.equal(field(again, HOURS).value, "48");
  assert.equal(field(again, FROM).value, "09:00");
});

test("real relay: a stale value from another admin gives the 409 message and keeps the typed values", {
  skip,
}, async () => {
  const api = first;
  const other = second;
  const t = await show(api);
  type(t, HOURS, "30");
  // Another admin (another computer) saves the same setting after this page loaded.
  const list = await other.rulesSettings();
  const row = list.settings.find((s) => s.key === "outreach.ignored_hours");
  await other.saveRulesSettings([
    { key: row.key, value: 100, expectedVersion: row.version },
  ]);
  await press(t, save(t));
  await t.waitFor(() =>
    t.screen.getByText(
      "Someone else changed this setting. Review the new value and try again.",
    ),
  );
  assert.equal(field(t, HOURS).value, "30");
  assert.ok(bar(t));
  await press(t, save(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  const after = await api.rulesSettings();
  assert.equal(
    after.settings.find((s) => s.key === "outreach.ignored_hours").value,
    30,
  );
});

test("real relay: a section the relay refuses shows its error and the other sections stay saved", {
  skip,
}, async () => {
  const api = first;
  const t = await show(api);
  type(t, HOURS, "55");
  // The relay allows one free preview for a contact at most 10 times: the page's own check lets 99 through.
  type(t, "Free previews for one number or email", "99");
  await press(t, save(t));
  await t.waitFor(() => t.screen.getByText("Use a value between 1 and 10."));
  assert.ok(bar(t));
  const list = await api.rulesSettings();
  const value = (key) => list.settings.find((s) => s.key === key)?.value;
  assert.equal(value("outreach.ignored_hours"), 55, "quiet was saved");
  assert.equal(
    value("preview.per_contact"),
    1,
    "the refused section saved nothing",
  );
});
