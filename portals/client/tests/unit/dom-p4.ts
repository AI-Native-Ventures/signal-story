// The DOM setup the Phase 4 screen tests share (WeekPosts, AllWeeks, Months, Approve, PostSettings, Photos, Change): one
// jsdom window per test file, React's act environment on, and a cleanup after each test. Call `setupDom()` once at the top of a
// test file. (Home and Terms keep their own copy of this setup.)
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before } from "node:test";
import { JSDOM } from "jsdom";

/** The fixture of a board, as the harness loads it: ui-refs/fixtures/client/<Board>.json. */
export function fixtureOf<T>(board: string): T {
  return JSON.parse(
    readFileSync(
      path.resolve(
        import.meta.dirname,
        `../../../../ui-refs/fixtures/client/${board}.json`,
      ),
      "utf8",
    ),
  ) as T;
}

/** Registers the jsdom window and its cleanup with node:test. Returns the window for tests that need its classes. */
export function setupDom(): JSDOM {
  const dom = new JSDOM("<!doctype html><html><body></body></html>", {
    url: "http://localhost",
  });
  before(() => {
    Object.assign(globalThis, {
      document: dom.window.document,
      window: dom.window,
      HTMLElement: dom.window.HTMLElement,
      HTMLAnchorElement: dom.window.HTMLAnchorElement,
      Node: dom.window.Node,
      File: dom.window.File,
      IS_REACT_ACT_ENVIRONMENT: true,
    });
  });
  afterEach(async () => {
    const { cleanup } = await import("@testing-library/react");
    cleanup();
  });
  after(() => dom.window.close());
  return dom;
}
