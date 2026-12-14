// The session store: GET /me once, 401 is "signed out", clear and refresh.
import assert from "node:assert/strict";
import { test } from "node:test";
import { ApiError } from "./api.ts";
import { applyLanguage, htmlLang } from "./i18n.ts";
import { createSessionStore } from "./session.tsx";
import type { Session } from "./session.tsx";

const ME: Session = { id: "e1", name: "Nandi P.", status: "active", nextStep: "active", language: "en", tipsSeen: [] };

test("ensure asks once and keeps the answer; two callers at once share one request", async () => {
  let asked = 0;
  const store = createSessionStore(async () => {
    asked += 1;
    return ME;
  });
  assert.equal(store.get().status, "unknown");
  const [a, b] = await Promise.all([store.ensure(), store.ensure()]);
  await store.ensure();
  assert.equal(asked, 1);
  assert.deepEqual(a, { status: "signedIn", session: ME });
  assert.equal(a, b);
});

test("a 401 from /me is signed out, not an error; any other failure throws and asks again next time", async () => {
  let reply: () => Promise<Session> = async () => {
    throw new ApiError(401, "not_signed_in");
  };
  const store = createSessionStore(() => reply());
  assert.deepEqual(await store.ensure(), { status: "signedOut" });

  const fresh = createSessionStore(() => reply());
  reply = async () => {
    throw new ApiError(500, "http_500");
  };
  await assert.rejects(fresh.ensure(), ApiError);
  assert.equal(fresh.get().status, "unknown", "a server error is not 'signed out'");
  reply = async () => ME;
  assert.equal((await fresh.ensure()).status, "signedIn");
});

test("clear signs out, refresh asks again, and listeners hear both", async () => {
  let next: Session = ME;
  const store = createSessionStore(async () => next);
  let heard = 0;
  const stop = store.subscribe(() => {
    heard += 1;
  });
  await store.ensure();
  store.clear();
  assert.equal(store.get().status, "signedOut");
  next = { ...ME, nextStep: "agreement" };
  await store.refresh();
  assert.deepEqual(store.get(), { status: "signedIn", session: next });
  assert.equal(heard, 3);
  stop();
  store.clear();
  assert.equal(heard, 3, "a stopped listener hears nothing");
});

test("the page language is the person's (en or fr), English for anything else", () => {
  assert.equal(htmlLang("fr"), "fr");
  assert.equal(htmlLang(" FR "), "fr");
  assert.equal(htmlLang("de"), "en");
  assert.equal(htmlLang(undefined), "en");
  const doc = { documentElement: { lang: "" } } as unknown as Document;
  applyLanguage("fr", doc);
  assert.equal(doc.documentElement.lang, "fr");
});

test("an answer that was asked for before a clear() is dropped: a stale /me cannot sign the person back in", async () => {
  let answer: (session: Session) => void = () => {};
  const store = createSessionStore(
    () =>
      new Promise<Session>((resolve) => {
        answer = resolve;
      }),
  );
  const asked = store.refresh();
  store.clear(); // a 401 on another call, or a sign out, while /me is still on its way
  answer(ME);
  assert.deepEqual(await asked, { status: "signedOut" });
  assert.equal(store.get().status, "signedOut");
});

test("a failure of a stale /me is dropped too, and a refresh after the clear asks again", async () => {
  const replies: Array<{ resolve: (s: Session) => void; reject: (e: unknown) => void }> = [];
  const store = createSessionStore(
    () =>
      new Promise<Session>((resolve, reject) => {
        replies.push({ resolve, reject });
      }),
  );
  const first = store.refresh();
  store.clear();
  const second = store.refresh();
  assert.equal(replies.length, 2, "the stale request is not shared with the new one");
  replies[0]?.reject(new ApiError(500, "http_500"));
  assert.deepEqual(await first, { status: "signedOut" }, "a stale failure does not throw");
  replies[1]?.resolve(ME);
  assert.deepEqual(await second, { status: "signedIn", session: ME });
  assert.equal(store.get().status, "signedIn", "only the request made after the clear counts");
});
