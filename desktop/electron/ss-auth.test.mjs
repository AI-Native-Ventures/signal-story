import assert from "node:assert/strict";
import test from "node:test";
import {
  apiBaseFromEnv,
  createAuthLinkInbox,
  isAuthUrl,
  isSignalStoryUrl,
  parseAuthLink,
} from "./ss-auth.mjs";

const TOKEN = "Ab3-_".repeat(9).slice(0, 43);

test("parseAuthLink takes the token from signalstory://auth?t=", () => {
  assert.equal(TOKEN.length, 43);
  assert.equal(parseAuthLink(`signalstory://auth?t=${TOKEN}`), TOKEN);
  assert.equal(parseAuthLink(`SignalStory://AUTH/?t=${TOKEN}`), TOKEN);
});

test("parseAuthLink refuses everything that is not exactly an auth link", () => {
  const refused = [
    "",
    null,
    undefined,
    42,
    "signalstory://auth",
    "signalstory://auth?t=",
    `signalstory://auth?t=${TOKEN.slice(1)}`,
    `signalstory://auth?t=${TOKEN}x`,
    `signalstory://auth?t=${TOKEN}%22`,
    `signalstory://auth?t=${TOKEN}&t=${TOKEN}`,
    `signalstory://auth?t=${TOKEN}&x=1`,
    `signalstory://auth?x=${TOKEN}`,
    `signalstory://auth/extra?t=${TOKEN}`,
    `signalstory://auth?t=${TOKEN}#frag`,
    `signalstory://other?t=${TOKEN}`,
    `signalstory://user:pw@auth?t=${TOKEN}`,
    `signalstory://auth:80?t=${TOKEN}`,
    `signalstory:/auth?t=${TOKEN}`,
    `colony://auth?t=${TOKEN}`,
    `https://example.test/auth?t=${TOKEN}`,
    `signalstory://auth?t=${TOKEN}${"a".repeat(300)}`,
  ];
  for (const value of refused)
    assert.equal(parseAuthLink(value), null, String(value));
});

test("isSignalStoryUrl is true for the scheme only", () => {
  assert.equal(isSignalStoryUrl("signalstory://anything"), true);
  assert.equal(isSignalStoryUrl("SIGNALSTORY://x"), true);
  assert.equal(isSignalStoryUrl("colony://x"), false);
  assert.equal(isSignalStoryUrl("signalstory:x"), false);
  assert.equal(isSignalStoryUrl(null), false);
});

test("the inbox keeps the newest link until it is taken, once", () => {
  let told = 0;
  const inbox = createAuthLinkInbox({ notify: () => (told += 1) });
  assert.equal(inbox.take(), null);
  assert.equal(inbox.push(TOKEN), true);
  assert.equal(told, 1);
  assert.equal(inbox.hasPending(), true);
  const newer = "N".repeat(43);
  inbox.push(newer);
  assert.equal(told, 2);
  assert.equal(inbox.take(), newer);
  assert.equal(inbox.take(), null);
  assert.equal(inbox.hasPending(), false);
});

test("the inbox refuses anything that is not token-shaped", () => {
  const inbox = createAuthLinkInbox();
  for (const bad of [
    "",
    "short",
    "x".repeat(44),
    null,
    {},
    `${"a".repeat(42)}!`,
  ]) {
    assert.equal(inbox.push(bad), false);
  }
  assert.equal(inbox.take(), null);
});

test("SS_API_BASE is an https origin or http to this computer, nothing else", () => {
  assert.equal(apiBaseFromEnv({}), null);
  assert.equal(apiBaseFromEnv({ SS_API_BASE: "" }), null);
  assert.equal(
    apiBaseFromEnv({ SS_API_BASE: "https://api.example.test" }),
    "https://api.example.test",
  );
  assert.equal(
    apiBaseFromEnv({ SS_API_BASE: " http://127.0.0.1:5741/ " }),
    "http://127.0.0.1:5741",
  );
  assert.equal(
    apiBaseFromEnv({ SS_API_BASE: "http://localhost:5741" }),
    "http://localhost:5741",
  );
  for (const bad of [
    "http://api.example.test",
    "ftp://localhost",
    "https://a.test/path",
    "https://a.test?x=1",
    "https://u:p@a.test",
    "nonsense",
  ]) {
    assert.equal(apiBaseFromEnv({ SS_API_BASE: bad }), null, bad);
  }
});

test("isAuthUrl is true only for a signalstory link whose authority is auth", () => {
  assert.equal(isAuthUrl(`signalstory://auth?t=${TOKEN}`), true);
  assert.equal(isAuthUrl(`SIGNALSTORY://AUTH/?t=${TOKEN}`), true);
  assert.equal(isAuthUrl(`signalstory://user:pw@auth?t=${TOKEN}`), true);
  assert.equal(isAuthUrl("signalstory://auth:80?t=x"), true);
  assert.equal(isAuthUrl("signalstory://join?relay=x&code=y"), false);
  assert.equal(isAuthUrl("signalstory://message?channel=1&id=2"), false);
  assert.equal(isAuthUrl(`colony://auth?t=${TOKEN}`), false);
  assert.equal(isAuthUrl(null), false);
});
