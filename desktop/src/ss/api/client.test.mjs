// The Signal Story client: every request carries a NIP-98 event for the exact URL, method and body, signed by the
// device key through the host's signing command; errors keep the relay's code; only https or loopback is spoken to.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import {
  finalizeEvent,
  generateSecretKey,
  getPublicKey,
  verifyEvent,
} from "nostr-tools";
import { SsApiError, createSsApi, normalizeBaseUrl } from "./client.ts";

const secret = generateSecretKey();
const pubkey = getPublicKey(secret);

/** The host's `sign_event`: a real BIP-340 signature, so the header can be verified end to end. */
function sign(input) {
  return Promise.resolve(
    finalizeEvent(
      {
        kind: input.kind,
        content: input.content,
        tags: input.tags,
        created_at: 1_800_000_000,
      },
      secret,
    ),
  );
}

function jsonResponse(status, body) {
  return new Response(body === null ? "" : JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function recorder(reply) {
  const calls = [];
  const fetcher = async (url, init) => {
    calls.push({ url, init });
    return reply(url, init);
  };
  return { calls, fetcher };
}

function eventOf(init) {
  const header = init.headers.authorization;
  assert.match(header, /^Nostr [A-Za-z0-9+/=]+$/);
  return JSON.parse(Buffer.from(header.slice(6), "base64").toString("utf8"));
}

const tag = (event, name) => event.tags.find((t) => t[0] === name)?.[1];
const BASE = "https://api.example.test";

test("a POST is signed for its exact URL, method and body, and the signature verifies", async () => {
  const { calls, fetcher } = recorder(() =>
    jsonResponse(202, { retryAfterSeconds: 30 }),
  );
  const api = createSsApi({ baseUrl: BASE, sign, fetcher });
  const result = await api.requestLink("ada@example.test");
  assert.deepEqual(result, { retryAfterSeconds: 30 });

  const { url, init } = calls[0];
  assert.equal(url, `${BASE}/api/ss/auth/link`);
  assert.equal(init.method, "POST");
  assert.equal(init.body, JSON.stringify({ email: "ada@example.test" }));
  assert.equal(init.credentials, "omit");

  const event = eventOf(init);
  assert.equal(event.kind, 27235);
  assert.equal(event.pubkey, pubkey);
  assert.equal(verifyEvent(event), true);
  assert.equal(tag(event, "u"), url);
  assert.equal(tag(event, "method"), "POST");
  assert.equal(
    tag(event, "payload"),
    createHash("sha256").update(init.body).digest("hex"),
  );
});

test("a GET is signed without a payload tag and without a body", async () => {
  const me = {
    id: "1",
    email: "a@b.test",
    name: "Ada",
    role: "everything",
    permissions: [],
  };
  const { calls, fetcher } = recorder(() => jsonResponse(200, me));
  const api = createSsApi({ baseUrl: BASE, sign, fetcher });
  assert.equal((await api.me()).role, "everything");
  const { url, init } = calls[0];
  assert.equal(url, `${BASE}/api/ss/me`);
  assert.equal(init.body, undefined);
  const event = eventOf(init);
  assert.equal(tag(event, "method"), "GET");
  assert.equal(tag(event, "payload"), undefined);
  assert.equal(init.headers["content-type"], undefined);
});

test("two requests never share a signed event (the relay refuses a repeat)", async () => {
  const { calls, fetcher } = recorder(() =>
    jsonResponse(200, { id: "1", role: "everything" }),
  );
  const api = createSsApi({ baseUrl: BASE, sign, fetcher });
  await api.me();
  await api.me();
  assert.notEqual(eventOf(calls[0].init).id, eventOf(calls[1].init).id);
});

test("exchange sends the signed token proof and returns the admin id and role", async () => {
  const { calls, fetcher } = recorder(() =>
    jsonResponse(200, {
      adminId: "11111111-1111-1111-1111-111111111111",
      role: "run_the_day",
    }),
  );
  const api = createSsApi({ baseUrl: BASE, sign, fetcher });
  const input = {
    token: "t".repeat(43),
    devicePubkey: pubkey,
    deviceName: "Ada's Mac",
    platform: "macos",
    signature: "a".repeat(128),
  };
  assert.deepEqual(await api.exchange(input), {
    adminId: "11111111-1111-1111-1111-111111111111",
    role: "run_the_day",
  });
  assert.deepEqual(JSON.parse(calls[0].init.body), input);
  assert.equal(calls[0].url, `${BASE}/api/ss/auth/exchange`);
});

test("the relay's error code, status and wait time are kept", async () => {
  const api = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () =>
      jsonResponse(429, {
        error: "too_soon",
        message: "A link was just sent. Try again in 30 seconds.",
        retryAfterSeconds: 30,
      }),
  });
  await assert.rejects(api.requestLink("ada@example.test"), (error) => {
    assert.ok(error instanceof SsApiError);
    assert.equal(error.code, "too_soon");
    assert.equal(error.status, 429);
    assert.equal(error.retryAfterSeconds, 30);
    return true;
  });

  const expired = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () =>
      jsonResponse(401, { error: "link_used_or_expired", message: "x" }),
  });
  await assert.rejects(
    expired.exchange({
      token: "t".repeat(43),
      devicePubkey: pubkey,
      deviceName: "Mac",
      platform: "macos",
      signature: "a".repeat(128),
    }),
    (error) => error.code === "link_used_or_expired" && error.status === 401,
  );
});

test("a body that is not the relay's shape is invalid_response, not a crash", async () => {
  const api = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () => new Response("<html>oops</html>", { status: 200 }),
  });
  await assert.rejects(api.me(), (error) => error.code === "invalid_response");

  const failing = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () => new Response("bad gateway", { status: 502 }),
  });
  await assert.rejects(
    failing.me(),
    (error) => error.code === "unavailable" && error.status === 502,
  );
});

test("the response cap stops the read: a body with no length is not held past the cap", async () => {
  let pulled = 0;
  const chunk = new Uint8Array(64 * 1024).fill(0x61);
  const endless = new ReadableStream({
    pull(controller) {
      pulled += 1;
      controller.enqueue(chunk);
    },
  });
  const api = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () => new Response(endless, { status: 200 }),
  });
  await assert.rejects(api.me(), (error) => error.code === "invalid_response");
  // 256 KiB cap in 64 KiB pieces: the fifth piece crosses it, and nothing more is pulled after the cancel.
  assert.ok(pulled <= 8, `pulled ${pulled} pieces of an endless body`);

  // A declared length over the cap is refused, and the body is cancelled rather than read.
  let cancelled = false;
  const lying = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () =>
      new Response(
        new ReadableStream({
          pull(controller) {
            controller.enqueue(chunk);
          },
          cancel() {
            cancelled = true;
          },
        }),
        {
          status: 200,
          headers: { "content-length": String(10 * 1024 * 1024) },
        },
      ),
  });
  await assert.rejects(
    lying.me(),
    (error) => error.code === "invalid_response",
  );
  assert.equal(cancelled, true);

  // A multi-byte body is counted in bytes, not characters: 100k three-byte characters are 300 KB.
  const wide = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () => new Response("€".repeat(100_000), { status: 200 }),
  });
  await assert.rejects(wide.me(), (error) => error.code === "invalid_response");
});

test("a network failure, a timeout and a signing failure are told apart", async () => {
  const offline = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () => {
      throw new TypeError("fetch failed");
    },
  });
  await assert.rejects(offline.me(), (error) => error.code === "network_error");

  const slow = createSsApi({
    baseUrl: BASE,
    sign,
    timeoutMs: 20,
    fetcher: (_url, init) =>
      new Promise((_resolve, reject) => {
        init.signal.addEventListener("abort", () =>
          reject(new DOMException("aborted", "AbortError")),
        );
      }),
  });
  await assert.rejects(slow.me(), (error) => error.code === "timeout");

  const unsigned = createSsApi({
    baseUrl: BASE,
    sign: async () => {
      throw new Error("keyring locked");
    },
    fetcher: async () => jsonResponse(200, {}),
  });
  await assert.rejects(
    unsigned.me(),
    (error) => error.code === "signing_failed",
  );
});

test("only https, or http to this computer, with nothing but an origin", () => {
  assert.equal(
    normalizeBaseUrl("https://api.example.test"),
    "https://api.example.test",
  );
  assert.equal(
    normalizeBaseUrl("https://api.example.test/"),
    "https://api.example.test",
  );
  assert.equal(
    normalizeBaseUrl("http://localhost:5741"),
    "http://localhost:5741",
  );
  assert.equal(
    normalizeBaseUrl("http://127.0.0.1:5741"),
    "http://127.0.0.1:5741",
  );
  assert.equal(normalizeBaseUrl("http://[::1]:5741"), "http://[::1]:5741");
  for (const bad of [
    "http://api.example.test",
    "ftp://localhost",
    "ws://localhost:3000",
  ]) {
    assert.throws(
      () => normalizeBaseUrl(bad),
      (e) => e.code === "insecure_transport",
      bad,
    );
  }
  for (const bad of [
    "not a url",
    "https://user:pw@api.example.test",
    "https://api.example.test?x=1",
    "https://api.example.test#frag",
  ]) {
    assert.throws(
      () => normalizeBaseUrl(bad),
      (e) => e.code === "invalid_base_url",
      bad,
    );
  }
});

test("the base URL is read on every request and an unsafe one stops the request before it is signed", async () => {
  let base = BASE;
  let signed = 0;
  const { calls, fetcher } = recorder(() =>
    jsonResponse(200, { id: "1", role: "everything" }),
  );
  const api = createSsApi({
    baseUrl: () => base,
    sign: (input) => {
      signed += 1;
      return sign(input);
    },
    fetcher,
  });
  await api.me();
  base = "http://api.example.test";
  await assert.rejects(
    api.me(),
    (error) => error.code === "insecure_transport",
  );
  assert.equal(calls.length, 1);
  assert.equal(signed, 1);
});

test("thisComputer is null on a 404 and passes other failures through", async () => {
  const none = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () => new Response("", { status: 404 }),
  });
  assert.equal(await none.thisComputer(), null);

  const found = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () => jsonResponse(200, { id: "c1", name: "Studio Mac" }),
  });
  assert.deepEqual(await found.thisComputer(), {
    id: "c1",
    name: "Studio Mac",
  });

  const down = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () => jsonResponse(503, { error: "unavailable" }),
  });
  await assert.rejects(down.thisComputer(), (error) => error.status === 503);
});

test("linking WhatsApp posts only the connection id (no key) and keeps the relay's refusal code", async () => {
  const id = "5195e000-0000-4000-8000-0000000000aa";
  const { calls, fetcher } = recorder(() =>
    jsonResponse(200, { status: "checking" }),
  );
  const api = createSsApi({ baseUrl: BASE, sign, fetcher });
  await api.linkWhatsapp(id);
  assert.equal(calls[0].url, `${BASE}/api/ss/connections/whatsapp_business`);
  assert.equal(calls[0].init.method, "POST");
  assert.deepEqual(JSON.parse(calls[0].init.body), {
    config: { connection_id: id },
  });
  assert.equal(tag(eventOf(calls[0].init), "method"), "POST");

  const refused = recorder(() =>
    jsonResponse(422, {
      error: "connection_not_found",
      message: "Colony does not know that number.",
    }),
  );
  const refusing = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: refused.fetcher,
  });
  await assert.rejects(
    () => refusing.linkWhatsapp(id),
    (error) =>
      error instanceof SsApiError &&
      error.code === "connection_not_found" &&
      error.status === 422,
  );
});

test("the connections list is a signed GET and must carry rows", async () => {
  const ok = recorder(() => jsonResponse(200, { rows: [{ kind: "github" }] }));
  const api = createSsApi({ baseUrl: BASE, sign, fetcher: ok.fetcher });
  assert.deepEqual(await api.connections(), { rows: [{ kind: "github" }] });
  assert.equal(ok.calls[0].url, `${BASE}/api/ss/connections`);
  assert.equal(ok.calls[0].init.method, "GET");
  const bad = recorder(() => jsonResponse(200, { nothing: true }));
  const broken = createSsApi({ baseUrl: BASE, sign, fetcher: bad.fetcher });
  await assert.rejects(
    () => broken.connections(),
    (error) => error instanceof SsApiError && error.code === "invalid_response",
  );
});

// ---------- P1-T13: People, Roles, My profile and the Activity log ----------

test("the settings calls use the relay's paths, methods and bodies", async () => {
  const { calls, fetcher } = recorder((url) => {
    if (url.endsWith("/admins")) return jsonResponse(200, { admins: [] });
    if (url.includes("/devices") && !url.includes("sign-out"))
      return jsonResponse(200, { devices: [] });
    if (url.endsWith("/me"))
      return jsonResponse(200, { id: "1", role: "everything", notify: {} });
    if (url.includes("/roles"))
      return jsonResponse(200, { permissions: [], roles: [] });
    return jsonResponse(200, { ok: true });
  });
  const api = createSsApi({ baseUrl: BASE, sign, fetcher });
  await api.admins();
  await api.changeAdminRole("a/b", "see_money");
  await api.roles();
  await api.updateMe({ name: "Ada", notify: { a: true } });
  await api.devices();
  await api.signOutDevice("k1");
  await api.signOutEverywhere();
  await api.putSetting("people.stand_in_admin_id", "x");
  await api.inviteAdmin({
    name: "Z",
    email: "z@example.test",
    role: "run_the_day",
    days: 7,
  });
  const seen = calls.map((c) => [
    c.init.method,
    c.url.slice(BASE.length),
    c.init.body,
  ]);
  assert.deepEqual(seen, [
    ["GET", "/api/ss/admins", undefined],
    ["PATCH", "/api/ss/admins/a%2Fb", JSON.stringify({ role: "see_money" })],
    ["GET", "/api/ss/roles", undefined],
    [
      "PATCH",
      "/api/ss/me",
      JSON.stringify({ name: "Ada", notify: { a: true } }),
    ],
    ["GET", "/api/ss/devices", undefined],
    ["POST", "/api/ss/devices/k1/sign-out", undefined],
    ["POST", "/api/ss/devices/sign-out-everywhere", undefined],
    [
      "PUT",
      "/api/ss/settings/people.stand_in_admin_id",
      JSON.stringify({ value: "x" }),
    ],
    [
      "POST",
      "/api/ss/admins/invites",
      JSON.stringify({
        email: "z@example.test",
        role: "run_the_day",
        name: "Z",
        days: 7,
      }),
    ],
  ]);
});

test("the activity call sends only the filters that are set, and keeps the next marker", async () => {
  const { calls, fetcher } = recorder(() =>
    jsonResponse(200, { rows: [], next: "123.9" }),
  );
  const api = createSsApi({ baseUrl: BASE, sign, fetcher });
  const page = await api.activity({
    who: "person:p1",
    what: "admin.role_changed",
    cursor: "99.1",
  });
  assert.equal(page.next, "123.9");
  const url = new URL(calls[0].url);
  assert.equal(url.pathname, "/api/ss/activity");
  assert.equal(url.searchParams.get("who"), "person:p1");
  assert.equal(url.searchParams.get("what"), "admin.role_changed");
  assert.equal(url.searchParams.get("cursor"), "99.1");
  assert.equal(url.searchParams.has("from"), false);
  await api.activity({});
  assert.equal(calls[1].url, `${BASE}/api/ss/activity`);
});

test("a settings refusal keeps its code over its sentence, and its message", async () => {
  // The settings routes answer `{ error: "sentence", code: "machine_code", message: "detail" }`:
  // the code field wins over the sentence, and the detail stays the error's message.
  const refused = recorder(() =>
    jsonResponse(422, {
      error: "That person can no longer stand in.",
      code: "stand_in_cannot_approve",
      message: "Naledi K. cannot stand in.",
    }),
  );
  const api = createSsApi({ baseUrl: BASE, sign, fetcher: refused.fetcher });
  await assert.rejects(
    () => api.putSetting("people.stand_in_admin_id", "x"),
    (e) =>
      e instanceof SsApiError &&
      e.code === "stand_in_cannot_approve" &&
      e.message === "Naledi K. cannot stand in." &&
      e.status === 422,
  );

  // Without a code field, the error field is the code, as on the other routes.
  const sentenceOnly = recorder(() =>
    jsonResponse(403, { error: "Your role does not allow this." }),
  );
  const other = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: sentenceOnly.fetcher,
  });
  await assert.rejects(
    () => other.putSetting("people.stand_in_admin_id", "x"),
    (e) => e instanceof SsApiError && e.status === 403,
  );
});

test("the stand-in answer keeps how long an approval waits", async () => {
  const api = createSsApi({
    baseUrl: BASE,
    sign,
    fetcher: async () =>
      jsonResponse(200, {
        standIn: null,
        afterMinutes: 90,
        dailyList: { deadlineMinute: 480, send: true },
        posts: { deadlineDay: 0, deadlineMinute: 1200, schedule: true },
        moneyWaits: true,
      }),
  });
  const standin = await api.standin();
  assert.equal(standin.afterMinutes, 90);
  assert.equal(standin.moneyWaits, true);
});

test("a failure keeps the relay's error code whichever field it comes in", async () => {
  const withError = recorder(() =>
    jsonResponse(409, { error: "last_everything_admin", message: "x" }),
  );
  const a = createSsApi({ baseUrl: BASE, sign, fetcher: withError.fetcher });
  await assert.rejects(
    () => a.changeAdminRole("1", "see_money"),
    (e) =>
      e instanceof SsApiError &&
      e.code === "last_everything_admin" &&
      e.status === 409,
  );
});
