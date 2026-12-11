// teamApi: base path /api/ss/team over portal-core's portalApi, the 401 rule and the 403 rule. A fake fetch, no network.
import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { ApiError, TEAM_BASE, setSignedOutHandler, teamApi } from "./api.ts";
import { createSessionStore, handleSignedOut } from "./session.tsx";
import type { Session } from "./session.tsx";

type Call = { url: string; init: RequestInit };
let calls: Call[] = [];
let reply: () => Response = () => new Response("{}", { status: 200 });
let signedOutCount = 0;
let restore: () => void = () => {};

beforeEach(() => {
  calls = [];
  signedOutCount = 0;
  reply = () => new Response("{}", { status: 200 });
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    calls.push({ url: String(input), init: init ?? {} });
    return reply();
  }) as typeof fetch;
  const previous = setSignedOutHandler(() => {
    signedOutCount += 1;
  });
  restore = () => setSignedOutHandler(previous);
});

afterEach(() => restore());

const json = (status: number, body: unknown) => () =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });

const ME: Session = { id: "e1", name: "Nandi P.", status: "active", nextStep: "active", language: "en" };

test("every call goes under /api/ss/team with the session cookie", async () => {
  assert.equal(TEAM_BASE, "/api/ss/team");
  await teamApi.get("/me");
  await teamApi.post("/tips/seen", { tip: "calls" });
  await teamApi.patch("/me", { language: "fr" });
  await teamApi.put("/x", {});
  assert.deepEqual(
    calls.map((c) => [c.init.method, c.url]),
    [
      ["GET", "/api/ss/team/me"],
      ["POST", "/api/ss/team/tips/seen"],
      ["PATCH", "/api/ss/team/me"],
      ["PUT", "/api/ss/team/x"],
    ],
  );
  assert.ok(calls.every((c) => c.init.credentials === "same-origin"));
  assert.equal(calls[1]?.init.body, '{"tip":"calls"}');
});

test("a 401 runs the signed-out handler and still throws the ApiError", async () => {
  reply = json(401, { error: "not_signed_in" });
  await assert.rejects(teamApi.get("/calls"), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 401);
    assert.equal(error.code, "not_signed_in");
    return true;
  });
  assert.equal(signedOutCount, 1);
});

test("a 401 clears the session and goes to /sign-in", async () => {
  const store = createSessionStore(async () => ME);
  await store.ensure();
  assert.equal(store.get().status, "signedIn");
  const went: string[] = [];
  setSignedOutHandler(() => handleSignedOut(store, (to) => went.push(to)));
  reply = json(401, { error: "not_signed_in" });
  await assert.rejects(teamApi.get("/calls"), ApiError);
  assert.equal(store.get().status, "signedOut");
  assert.deepEqual(went, ["/sign-in"]);
});

test("a 403 not_allowed throws an ApiError and does not navigate or sign out", async () => {
  reply = json(403, { error: "not_allowed" });
  await assert.rejects(teamApi.get("/calls/7"), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 403);
    assert.equal(error.code, "not_allowed");
    return true;
  });
  assert.equal(signedOutCount, 0, "a 403 is not a signed out person");
});

test("a 401 from /auth/* is the sign-in's own answer (wrong_code), not a signed out person", async () => {
  reply = json(401, { error: "wrong_code" });
  await assert.rejects(teamApi.post("/auth/verify", { cell: "0735550118", code: "000000" }), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.code, "wrong_code");
    return true;
  });
  assert.equal(signedOutCount, 0);
});

test("handle401: false lets the one 'who am I' call see its 401 without the handler", async () => {
  reply = json(401, { error: "not_signed_in" });
  await assert.rejects(teamApi.get("/me", { handle401: false }), ApiError);
  assert.equal(signedOutCount, 0);
});

test("a network failure is an ApiError with status 0 and does not sign anyone out", async () => {
  globalThis.fetch = (async () => {
    throw new TypeError("offline");
  }) as typeof fetch;
  await assert.rejects(teamApi.get("/calls"), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 0);
    return true;
  });
  assert.equal(signedOutCount, 0);
});
