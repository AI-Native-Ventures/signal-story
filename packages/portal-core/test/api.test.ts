// portalApi (same-origin fetch, ApiError, the preview token) and useEvents (EventSource with backoff and a resync on
// every reconnect). Both run against fakes: a fake fetch, a fake EventSource and fake timers. No network.
import assert from "node:assert/strict";
import { afterEach, beforeEach, mock, test } from "node:test";
import { ApiError, portalApi, setPreviewToken } from "../src/api.ts";
import { backoffDelay, connectEvents } from "../src/events.ts";

// ---- portalApi ----

type Call = { url: string; init: RequestInit };
let calls: Call[] = [];
let reply: () => Response = () => new Response("{}", { status: 200 });

beforeEach(() => {
  calls = [];
  reply = () => new Response("{}", { status: 200 });
  setPreviewToken(null);
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    calls.push({ url: String(input), init: init ?? {} });
    return reply();
  }) as typeof fetch;
});

const header = (call: Call | undefined, name: string) => new Headers(call?.init.headers).get(name);

test("header X-Preview-Token is absent before setPreviewToken and present after", async () => {
  await portalApi.get("/api/portal/me");
  assert.equal(header(calls[0], "X-Preview-Token"), null);

  setPreviewToken("tok_abc");
  await portalApi.get("/api/portal/me");
  await portalApi.post("/api/portal/pay", { plan: "basic" });
  await portalApi.put("/api/portal/domain", { choice: "own" });
  assert.deepEqual(
    calls.slice(1).map((c) => header(c, "X-Preview-Token")),
    ["tok_abc", "tok_abc", "tok_abc"],
  );

  setPreviewToken(null);
  await portalApi.get("/api/portal/me");
  assert.equal(header(calls[4], "X-Preview-Token"), null, "a cleared token is not sent");
});

test("every call is a same-origin fetch with credentials same-origin, and the path is used as given", async () => {
  await portalApi.get("/api/portal/me");
  await portalApi.post("/api/portal/pay", { plan: "basic" });
  await portalApi.put("/api/portal/domain", { choice: "own" });
  assert.deepEqual(
    calls.map((c) => [c.url, c.init.method, c.init.credentials]),
    [
      ["/api/portal/me", "GET", "same-origin"],
      ["/api/portal/pay", "POST", "same-origin"],
      ["/api/portal/domain", "PUT", "same-origin"],
    ],
  );
});

test("patch sends the method PATCH with the body as JSON", async () => {
  await portalApi.patch("/api/ss/team/me", { language: "zu" });
  assert.equal(calls[0]?.init.method, "PATCH");
  assert.equal(calls[0]?.init.body, '{"language":"zu"}');
  assert.equal(header(calls[0], "Content-Type"), "application/json");
  assert.equal(calls[0]?.init.credentials, "same-origin");
});

test("post and put send the body as JSON, get sends none", async () => {
  await portalApi.get("/a");
  await portalApi.post("/b", { n: 1, s: "x" });
  await portalApi.put("/c", { ok: true });
  await portalApi.post("/d");
  assert.equal(calls[0]?.init.body, undefined);
  assert.equal(header(calls[0], "Content-Type"), null);
  assert.equal(calls[1]?.init.body, '{"n":1,"s":"x"}');
  assert.equal(header(calls[1], "Content-Type"), "application/json");
  assert.equal(calls[2]?.init.body, '{"ok":true}');
  assert.equal(calls[3]?.init.body, undefined, "a post with no body sends none");
});

test("a good reply is its parsed JSON, and an empty reply is undefined", async () => {
  reply = () => new Response('{"name":"Kasi Coals"}', { status: 200 });
  assert.deepEqual(await portalApi.get("/x"), { name: "Kasi Coals" });
  reply = () => new Response(null, { status: 204 });
  assert.equal(await portalApi.get("/x"), undefined);
});

test('a 401 body {"error":"signed_out"} gives ApiError.code === "signed_out"', async () => {
  reply = () => new Response('{"error":"signed_out"}', { status: 401 });
  await assert.rejects(portalApi.get("/api/portal/me"), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 401);
    assert.equal(error.code, "signed_out");
    return true;
  });
});

test("other failures carry the server's code, or http_<status> when there is none", async () => {
  reply = () => new Response('{"error":"quote_expired"}', { status: 409 });
  await assert.rejects(portalApi.post("/p"), { status: 409, code: "quote_expired" });
  reply = () => new Response("<html>bad gateway</html>", { status: 502 });
  await assert.rejects(portalApi.get("/p"), { status: 502, code: "http_502" });
  reply = () => new Response('{"error":"x"}', { status: 401 });
  await assert.rejects(portalApi.get("/p"), { status: 401, code: "x" });
  reply = () => new Response("{}", { status: 401 });
  await assert.rejects(portalApi.get("/p"), { status: 401, code: "http_401" });
});

test("a network failure is an ApiError with status 0 and code network", async () => {
  globalThis.fetch = (async () => {
    throw new TypeError("Failed to fetch");
  }) as typeof fetch;
  await assert.rejects(portalApi.get("/p"), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 0);
    assert.equal(error.code, "network");
    return true;
  });
});

// ---- events ----

class FakeEventSource {
  static instances: FakeEventSource[] = [];
  url: string;
  closed = false;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((event: { data: string }) => void) | null = null;
  constructor(url: string) {
    this.url = url;
    FakeEventSource.instances.push(this);
  }
  close() {
    this.closed = true;
  }
  open() {
    this.onopen?.();
  }
  fail() {
    this.onerror?.();
  }
  say(data: string) {
    this.onmessage?.({ data });
  }
}

const source = (n: number) => FakeEventSource.instances[n] as FakeEventSource;

beforeEach(() => {
  FakeEventSource.instances = [];
  mock.timers.enable({ apis: ["setTimeout"] });
});
afterEach(() => mock.timers.reset());

test("backoffDelay is 1000, 2000, 4000, 8000, 16000, then 30000 and stays there", () => {
  assert.deepEqual([0, 1, 2, 3, 4, 5, 6, 20].map(backoffDelay), [1000, 2000, 4000, 8000, 16000, 30000, 30000, 30000]);
});

test("useEvents core: reconnect delays are 1000, 2000, 4000, then 8000 up to 30000 ms", () => {
  connectEvents("/api/portal/events", { onEvent: () => {}, EventSourceImpl: FakeEventSource as never });
  const seen: number[] = [];
  for (let attempt = 0; attempt < 7; attempt++) {
    const before = FakeEventSource.instances.length;
    source(before - 1).fail();
    // Just under the delay: still waiting. At the delay: a new connection.
    const delay = backoffDelay(attempt);
    mock.timers.tick(delay - 1);
    assert.equal(FakeEventSource.instances.length, before, `attempt ${attempt}: no new connection before ${delay} ms`);
    mock.timers.tick(1);
    assert.equal(FakeEventSource.instances.length, before + 1, `attempt ${attempt}: a new connection at ${delay} ms`);
    seen.push(delay);
  }
  assert.deepEqual(seen, [1000, 2000, 4000, 8000, 16000, 30000, 30000]);
});

test("a connection that opened resets the backoff to 1000", () => {
  connectEvents("/e", { onEvent: () => {}, EventSourceImpl: FakeEventSource as never });
  source(0).fail();
  mock.timers.tick(1000);
  source(1).fail();
  mock.timers.tick(2000);
  assert.equal(FakeEventSource.instances.length, 3);
  source(2).open();
  source(2).fail();
  mock.timers.tick(999);
  assert.equal(FakeEventSource.instances.length, 3);
  mock.timers.tick(1);
  assert.equal(FakeEventSource.instances.length, 4, "after an open the wait is 1000 again, not 4000");
});

test("onResync is called on every reconnect that opens, never on the first connection", () => {
  let resyncs = 0;
  connectEvents("/e", { onEvent: () => {}, onResync: () => resyncs++, EventSourceImpl: FakeEventSource as never });
  source(0).open();
  assert.equal(resyncs, 0, "the first open is not a reconnect");
  source(0).fail();
  mock.timers.tick(1000);
  assert.equal(resyncs, 0, "not before the new connection is open");
  source(1).open();
  assert.equal(resyncs, 1);
  source(1).fail();
  mock.timers.tick(1000);
  source(2).open();
  assert.equal(resyncs, 2);
});

test("any open that follows a failure is a resync, even when the first connection never opened", () => {
  let resyncs = 0;
  connectEvents("/e", { onEvent: () => {}, onResync: () => resyncs++, EventSourceImpl: FakeEventSource as never });
  source(0).fail();
  mock.timers.tick(1000);
  source(1).open();
  assert.equal(resyncs, 1, "events may have been missed between the page's own fetch and this open");
});

test("messages reach onEvent with their data, and close() stops everything", () => {
  const got: string[] = [];
  const stop = connectEvents("/e", { onEvent: (event) => got.push(event.data), EventSourceImpl: FakeEventSource as never });
  source(0).open();
  source(0).say('{"kind":"paid"}');
  assert.deepEqual(got, ['{"kind":"paid"}']);

  source(0).fail();
  stop();
  assert.equal(source(0).closed, true);
  mock.timers.tick(60_000);
  assert.equal(FakeEventSource.instances.length, 1, "no reconnect after close()");
});

test("close() while connected closes the connection and a late event is ignored", () => {
  const got: string[] = [];
  const stop = connectEvents("/e", { onEvent: (event) => got.push(event.data), EventSourceImpl: FakeEventSource as never });
  source(0).open();
  stop();
  source(0).say("late");
  assert.deepEqual(got, []);
  assert.equal(source(0).closed, true);
});

test("a 2xx whose body is not JSON (a proxy page) is an ApiError with code bad_response", async () => {
  reply = () => new Response("<html>gateway</html>", { status: 200 });
  await assert.rejects(portalApi.get("/api/portal/me"), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 200);
    assert.equal(error.code, "bad_response");
    return true;
  });
  reply = () => new Response(null, { status: 204 });
  assert.equal(await portalApi.put("/api/portal/x", {}), undefined);
});
