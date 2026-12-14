// Which pages a person may open, from the server's nextStep.
import assert from "node:assert/strict";
import { test } from "node:test";
import { NEXT_STEPS, allowedFor, isPublicPage, normalizePath, redirectFor } from "./guards.ts";
import type { NextStep } from "./guards.ts";

test("agreement allows /agreement and /me and sends /calls to /agreement", () => {
  const agreement = allowedFor("agreement");
  assert.equal(agreement.allows("/agreement"), true);
  assert.equal(agreement.allows("/me"), true);
  assert.equal(agreement.allows("/calls"), false);
  assert.equal(agreement.redirect("/calls"), "/agreement");
  assert.equal(agreement.redirect("/agreement"), null);
  assert.equal(agreement.home, "/agreement");
});

test("active allows /calls, /clients, /earnings, /guide and /me, and everything under them", () => {
  const active = allowedFor("active");
  for (const page of ["/calls", "/clients", "/earnings", "/guide", "/me"]) {
    assert.equal(active.allows(page), true, page);
    assert.equal(active.allows(`${page}/anything`), true, `${page}/anything`);
    assert.equal(active.redirect(page), null, page);
  }
  assert.equal(active.allows("/training"), false);
  assert.equal(active.redirect("/join/sent"), "/calls");
});

test("a page prefix covers whole segments only", () => {
  const active = allowedFor("active");
  assert.equal(active.allows("/callsx"), false);
  assert.equal(active.allows("/calls-and-more"), false);
  assert.equal(active.allows("/me/../calls"), false, "no path is trusted beyond its own segments");
});

test("before approval, /calls and /training go to the page of the step (the e2e guards)", () => {
  assert.equal(allowedFor("sent").redirect("/calls"), "/join/sent");
  assert.equal(allowedFor("waiting").redirect("/calls"), "/join/waiting");
  assert.equal(allowedFor("declined").redirect("/calls"), "/join/declined");
  assert.equal(allowedFor("agreement").redirect("/training"), "/agreement");
  assert.equal(allowedFor("training").redirect("/calls"), "/training");
  assert.equal(allowedFor("training").redirect("/training/quiz"), null);
});

test("every step opens its own home page and the account, and never another step's page", () => {
  const homes = new Map<NextStep, string>();
  for (const step of NEXT_STEPS) {
    const allowed = allowedFor(step);
    homes.set(step, allowed.home);
    assert.equal(allowed.allows(allowed.home), true, `${step} opens ${allowed.home}`);
    assert.equal(allowed.allows("/me"), true, `${step} opens /me`);
  }
  assert.equal(new Set(homes.values()).size, NEXT_STEPS.length, "six steps, six different homes");
  for (const step of ["sent", "waiting", "declined"] as const)
    for (const other of ["/join/sent", "/join/waiting", "/join/declined"])
      assert.equal(allowedFor(step).allows(other), other === allowedFor(step).home, `${step} and ${other}`);
});

test("a step the app does not know (a newer server) gets the account page only", () => {
  const unknown = allowedFor("on_holiday" as NextStep);
  assert.equal(unknown.home, "/me");
  assert.equal(unknown.allows("/me"), true);
  assert.equal(unknown.allows("/calls"), false);
  assert.equal(unknown.redirect("/calls"), "/me");
});

test("signed out: the apply and sign-in pages open, / goes to apply, the rest goes to sign in", () => {
  for (const page of ["/join", "/join/about", "/join/code", "/sign-in", "/sign-in/code"]) {
    assert.equal(isPublicPage(page), true, page);
    assert.equal(redirectFor(null, page), null, page);
  }
  assert.equal(redirectFor(null, "/"), "/join");
  for (const page of ["/calls", "/me", "/agreement", "/join/sent", "/join/waiting", "/training"])
    assert.equal(redirectFor(null, page), "/sign-in", page);
});

test("signed in: the public pages and / are not for them, they go to the page of their step", () => {
  assert.equal(redirectFor("active", "/"), "/calls");
  assert.equal(redirectFor("active", "/sign-in"), "/calls");
  assert.equal(redirectFor("sent", "/join"), "/join/sent");
  assert.equal(redirectFor("agreement", "/join/code"), "/agreement");
  assert.equal(redirectFor("active", "/calls"), null);
});

test("query, hash and a trailing slash do not change the answer", () => {
  assert.equal(normalizePath("/calls/?tab=done"), "/calls");
  assert.equal(normalizePath("/calls#top"), "/calls");
  assert.equal(normalizePath("/"), "/");
  assert.equal(normalizePath(""), "/");
  assert.equal(redirectFor("active", "/calls/?tab=done"), null);
  assert.equal(redirectFor("agreement", "/calls/?tab=done"), "/agreement");
  assert.equal(redirectFor(null, "/sign-in/"), null);
});
