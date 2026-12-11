// The guarded app frame, end to end in jsdom: the real router (memory history), the real session store over a fake fetch, and
// stand-in routes. Proves the guard sends a person to the page of their nextStep, a signed out person to sign in, and that a
// 401 on a call ends the session and lands on /sign-in.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { RouteFactory } from "./router.tsx";
import type { Session } from "./session.tsx";

// TanStack Router decides "server" or "browser" from the Node export condition: under plain Node it is a server, which does
// not follow a redirect. NODE_ENV=test switches it to "ask the document", and the document below is a browser's.
process.env.NODE_ENV = "test";

const dom = new JSDOM("<!doctype html><html><body></body></html>", { url: "http://localhost" });

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    window: dom.window,
    self: dom.window,
    history: dom.window.history,
    addEventListener: dom.window.addEventListener.bind(dom.window),
    removeEventListener: dom.window.removeEventListener.bind(dom.window),
    dispatchEvent: dom.window.dispatchEvent.bind(dom.window),
    scrollTo: () => {},
    location: dom.window.location,
    sessionStorage: dom.window.sessionStorage,
    localStorage: dom.window.localStorage,
    requestAnimationFrame: (cb: () => void) => setTimeout(cb, 0),
    cancelAnimationFrame: (id: number) => clearTimeout(id),
    HTMLElement: dom.window.HTMLElement,
    Node: dom.window.Node,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
});

let restore: Array<() => void> = [];
afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
  for (const undo of restore) undo();
  restore = [];
});

after(() => dom.window.close());

const ME = (nextStep: Session["nextStep"]): Session => ({
  id: "e1",
  name: "Nandi P.",
  status: "active",
  nextStep,
  language: "en",
});

/** Fake fetch: GET /api/ss/team/me answers `me` (or 401 when null), anything else answers `other`. */
function fakeServer(me: Session | null, other: { status: number; body: unknown } = { status: 200, body: {} }) {
  const seen: string[] = [];
  const original = globalThis.fetch;
  globalThis.fetch = (async (input: RequestInfo | URL) => {
    const url = String(input);
    seen.push(url);
    if (url === "/api/ss/team/me")
      return me === null
        ? new Response(JSON.stringify({ error: "not_signed_in" }), { status: 401 })
        : new Response(JSON.stringify(me), { status: 200 });
    return new Response(JSON.stringify(other.body), { status: other.status });
  }) as typeof fetch;
  restore.push(() => {
    globalThis.fetch = original;
  });
  return seen;
}

async function mount(me: Session | null, path: string, other?: { status: number; body: unknown }) {
  const seen = fakeServer(me, other);
  const { createElement } = await import("react");
  const { act, render } = await import("@testing-library/react");
  const { RouterProvider, createMemoryHistory, createRoute } = await import("@tanstack/react-router");
  const { createAppRouter } = await import("./router.tsx");
  const { SessionProvider, createSessionStore, handleSignedOut } = await import("./session.tsx");
  const { setSignedOutHandler, teamApi } = await import("./api.ts");

  const store = createSessionStore(() => teamApi.get<Session>("/me", { handle401: false }));
  const page = (p: string, text: string): RouteFactory => (root) =>
    createRoute({ getParentRoute: () => root, path: p, component: () => createElement("p", null, text) });
  const router = createAppRouter({
    store,
    routes: [
      page("/join", "apply page"),
      page("/join/sent", "sent page"),
      page("/sign-in", "sign in page"),
      page("/agreement", "agreement page"),
      page("/calls", "calls page"),
      page("/me", "me page"),
    ],
    history: createMemoryHistory({ initialEntries: [path] }),
  });
  const previous = setSignedOutHandler(() => handleSignedOut(store, (to) => router.navigate({ to })));
  restore.push(() => setSignedOutHandler(previous));
  const view = render(createElement(SessionProvider, { store }, createElement(RouterProvider, { router })));
  // The guard asks /me, then the page opens: wait until the router has settled.
  await act(async () => {
    await router.load();
  });
  return { view, router, store, seen, teamApi, act };
}

test("a person at nextStep agreement who opens /calls lands on /agreement", async () => {
  const { view, router } = await mount(ME("agreement"), "/calls");
  assert.equal(router.state.location.pathname, "/agreement");
  assert.ok(view.getByText("agreement page"));
  assert.equal(view.queryByText("calls page"), null);
});

test("an active person opens /calls, and / and the sign-in page send them there", async () => {
  const first = await mount(ME("active"), "/calls");
  assert.equal(first.router.state.location.pathname, "/calls");
  assert.ok(first.view.getByText("calls page"));
  first.view.unmount();
  const root = await mount(ME("active"), "/");
  assert.equal(root.router.state.location.pathname, "/calls");
  root.view.unmount();
  const signIn = await mount(ME("active"), "/sign-in");
  assert.equal(signIn.router.state.location.pathname, "/calls");
});

test("before approval /calls goes to /join/sent", async () => {
  const { router, view } = await mount(ME("sent"), "/calls");
  assert.equal(router.state.location.pathname, "/join/sent");
  assert.ok(view.getByText("sent page"));
});

test("a signed out person: / goes to apply, a private page goes to sign in, sign in opens", async () => {
  const root = await mount(null, "/");
  assert.equal(root.router.state.location.pathname, "/join");
  root.view.unmount();
  const calls = await mount(null, "/calls");
  assert.equal(calls.router.state.location.pathname, "/sign-in");
  assert.ok(calls.view.getByText("sign in page"));
  assert.equal(calls.store.get().status, "signedOut");
});

test("a 401 on a later call ends the session and lands on /sign-in", async () => {
  const { router, store, teamApi, act } = await mount(ME("active"), "/calls", {
    status: 401,
    body: { error: "not_signed_in" },
  });
  assert.equal(store.get().status, "signedIn");
  await act(async () => {
    await teamApi.get("/calls/today").catch(() => undefined);
  });
  await act(async () => {
    await router.load();
  });
  assert.equal(store.get().status, "signedOut");
  assert.equal(router.state.location.pathname, "/sign-in");
});

test("a 403 not_allowed on a call keeps the person where they are", async () => {
  const { router, store, teamApi, act } = await mount(ME("active"), "/calls", {
    status: 403,
    body: { error: "not_allowed" },
  });
  await act(async () => {
    await teamApi.get("/calls/7").catch(() => undefined);
  });
  assert.equal(router.state.location.pathname, "/calls");
  assert.equal(store.get().status, "signedIn");
});
